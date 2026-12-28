//! Requests to the Eng Academi service: one connection for a whole command, plain errors, and patience when the
//! service is busy or the network drops.
use crate::{
    error::{Error, Kind, Result},
    session::Session,
    task::{Progress, Stage, Task},
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{
    hash::{BuildHasher, Hasher},
    io::{Cursor, Read},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use ureq::{
    http::{Method, Request, Response},
    tls::{PemItem, RootCerts, TlsConfig},
    Agent, Body, Proxy, SendBody,
};
use url::Url;

/// Nothing at all from the other side for this long means the connection is dead.
const SILENCE: Duration = Duration::from_secs(60);
/// A push may wait its turn and then be checked, all before the first byte of the answer.
const VERDICT: Duration = Duration::from_secs(180);
const JSON_LIMIT: u64 = 64 * 1024 * 1024;

static PROGRAM: OnceLock<&'static str> = OnceLock::new();

/// Name the program that uses this library, before its first request. The website shows it to the person who approves a
/// sign-in: `trunk-desktop`, or `trunk-cli` when nothing was said.
pub fn introduce(program: &'static str) {
    PROGRAM.set(program).ok();
}

/// `trunk-cli/1.0.0`
pub(crate) fn program() -> String {
    format!(
        "{}/{}",
        PROGRAM.get().unwrap_or(&"trunk-cli"),
        env!("CARGO_PKG_VERSION")
    )
}

/// `windows; x86_64`
pub(crate) fn system() -> String {
    format!("{}; {}", std::env::consts::OS, std::env::consts::ARCH)
}

pub(crate) fn client_name() -> String {
    format!("{} ({})", program(), system())
}

/// ring builds for every system without further tools. What the note against it asks for, key exchange that a quantum
/// computer cannot break, both sides would have to offer.
#[allow(deprecated)]
fn cryptography() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub(crate) fn connect(base: &Url) -> Agent {
    let mut tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(cryptography());
    // Linux reads SSL_CERT_FILE by itself. Windows and macOS ask the system, which does not know the variable.
    if cfg!(any(windows, target_os = "macos")) {
        if let Some(roots) =
            std::env::var_os("SSL_CERT_FILE").and_then(|path| std::fs::read(path).ok())
        {
            let certificates = ureq::tls::parse_pem(&roots).filter_map(|item| match item {
                Ok(PemItem::Certificate(certificate)) => Some(certificate),
                _ => None,
            });
            tls = tls.root_certs(RootCerts::from(certificates.collect::<Vec<_>>()));
        }
    }
    Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent(client_name())
        .proxy(proxy_for(base))
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(SILENCE))
        .timeout_per_write(Some(SILENCE))
        // As many as one transfer of large files may have open.
        .max_idle_connections_per_host(16)
        .max_idle_connections(20)
        .tls_config(tls.build())
        .build()
        .new_agent()
}

/// The connections to one service, shared by everything a session does at the same time. A cancelled task has to end at
/// once, and that closes all of them for good. The other tasks notice and go on with new ones.
pub(crate) struct Line {
    base: Url,
    /// The connections, and how often they were replaced.
    now: Mutex<(usize, Agent)>,
}

impl Line {
    pub fn new(base: &Url) -> Self {
        Self {
            base: base.clone(),
            now: Mutex::new((0, connect(base))),
        }
    }
    pub fn agent(&self) -> Agent {
        self.now.lock().unwrap().1.clone()
    }
    fn times_cut(&self) -> usize {
        self.now.lock().unwrap().0
    }
    pub fn cut(&self) {
        let fresh = connect(&self.base);
        let old = {
            let mut now = self.now.lock().unwrap();
            now.0 += 1;
            std::mem::replace(&mut now.1, fresh)
        };
        old.shutdown();
    }
}

fn proxy_for(base: &Url) -> Option<Proxy> {
    if base.scheme() == "http" {
        return None;
    }
    // People behind a campus proxy often told Git about it and nothing else.
    let from_git = || {
        Proxy::new(
            &git2::Config::open_default()
                .ok()?
                .get_string("http.proxy")
                .ok()?,
        )
        .ok()
    };
    Proxy::try_from_env().or_else(from_git)
}

/// ` through the proxy proxy.campus.edu:8080`, or nothing. A password in the proxy's address stays out of it.
pub(crate) fn through(base: &Url) -> String {
    proxy_for(base)
        .map(|proxy| format!(" through the proxy {}:{}", proxy.host(), proxy.port()))
        .unwrap_or_default()
}

/// One question without a session, answered soon or not at all.
pub(crate) fn ask_once(base: &Url, path: &str, limit: Duration) -> Result<Answer> {
    let url = base
        .join(path)
        .map_err(|_| "Eng Academi's address is not valid.")?;
    let agent = connect(base);
    let request = agent
        .get(url.as_str())
        .header("X-Trunk-Client", client_name())
        .config()
        .timeout_global(Some(limit))
        .build();
    request
        .call()
        .and_then(Answer::read)
        .or_else(|e| Err(explain(e)?))
}

/// Read a public file, with nothing that tells one computer or person from another.
pub(crate) fn ask_quietly(address: &Url, limit: Duration) -> Result<Answer> {
    let agent = connect(address);
    let request = agent
        .get(address.as_str())
        .header("User-Agent", "trunk")
        .config()
        .timeout_global(Some(limit))
        .build();
    let who = address.host_str().unwrap_or("The website");
    request
        .call()
        .and_then(Answer::read)
        .or_else(|e| Err(unanswered(who, e)?))
}

pub(crate) struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    pub date: Option<String>,
    pub retry_after: Option<u64>,
}

impl Answer {
    pub fn read(mut response: Response<Body>) -> std::result::Result<Self, ureq::Error> {
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        let (date, retry_after) = (
            header("date"),
            header("retry-after").and_then(|v| v.parse().ok()),
        );
        Ok(Self {
            status: response.status().as_u16(),
            body: response
                .body_mut()
                .with_config()
                .limit(JSON_LIMIT)
                .read_to_vec()?,
            date,
            retry_after,
        })
    }

    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.body).map_err(|_| {
            "Eng Academi gave an answer that this version of Trunk does not understand. Update Trunk and try again.".into()
        })
    }

    fn detail(&self) -> Value {
        serde_json::from_slice::<Value>(&self.body)
            .map(|v| v["detail"].clone())
            .unwrap_or_default()
    }

    /// The service's own code. Absent from a server that does not know the request at all.
    pub fn code(&self) -> Option<String> {
        self.detail()["code"].as_str().map(str::to_owned)
    }

    /// What the service listed with its refusal. Empty when it cannot be read.
    pub fn list<T: DeserializeOwned + Default>(&self, field: &str) -> T {
        serde_json::from_value(self.detail()[field].clone()).unwrap_or_default()
    }

    /// Whether the service named something with its refusal, such as the `missing` parts of an upload.
    pub fn names(&self, field: &str) -> bool {
        !self.detail()[field].is_null()
    }

    pub fn error(&self) -> Error {
        let detail = self.detail();
        let code = detail["code"].as_str().unwrap_or_default();
        let kind = match (code, self.status) {
            ("stale_ref" | "not_fast_forward", _) => Kind::Stale,
            ("conflict" | "locked_file", _) => Kind::Conflict,
            (_, 401) => Kind::SignIn,
            (_, 403) => Kind::Forbidden,
            (_, 404) => Kind::NotFound,
            (_, 429 | 502..=504) => Kind::Busy,
            _ => Kind::Failed,
        };
        let message = detail["message"]
            .as_str()
            .or(detail.as_str())
            .filter(|m| !m.is_empty() && !code.is_empty());
        let message = message
            .map(crate::project::plain)
            .unwrap_or_else(|| match self.status {
                401 => "Your session has ended. Sign in again with trunk auth login.".into(),
                403 => "Your account does not have access to this.".into(),
                404 => {
                    "Eng Academi does not have this project, or your account cannot see it.".into()
                }
                429 => "Too many requests. Wait a moment and try again.".into(),
                502..=504 => {
                    "Eng Academi is not available right now. Try again in a few minutes.".into()
                }
                status => format!("Eng Academi could not do this (HTTP {status})."),
            });
        let error = Error::new(kind, message);
        if code.is_empty() {
            error
        } else {
            error.with_code(code)
        }
    }
}

/// What to send. A payload is a header and a large part that is read again for every attempt.
#[derive(Clone, Copy)]
pub(crate) enum Payload<'a> {
    Empty,
    Json(&'a Value),
    Push(&'a [u8], &'a [u8]),
}

pub(crate) struct Api<'a> {
    pub session: &'a Session,
    pub task: &'a Task,
    patience: Duration,
}

impl<'a> Api<'a> {
    /// Keeps trying for two minutes. TRUNK_WAIT is a number of seconds, up to five minutes, for unattended use.
    pub fn new(session: &'a Session, task: &'a Task) -> Self {
        let told = || {
            let wait = std::env::var("TRUNK_WAIT").ok()?;
            Some(wait.trim().parse().unwrap_or(300).min(300))
        };
        let patience = task
            .patience()
            .unwrap_or_else(|| Duration::from_secs(told().unwrap_or(120)));
        task.uses(session.line());
        Self {
            session,
            task,
            patience,
        }
    }

    /// Ask once. For questions that have a good answer without the network.
    pub fn impatient(self) -> Self {
        Self {
            patience: Duration::ZERO,
            ..self
        }
    }

    /// An address on this API. The session goes along to it, so it never is one of somebody else.
    pub fn url(&self, path: &str) -> Result<Url> {
        let base = self.session.base();
        let url = base.join(path.trim_start_matches('/')).ok();
        url.filter(|url| url.origin() == base.origin())
            .ok_or_else(|| "Eng Academi sent an address that is not valid.".into())
    }

    pub fn get(&self, url: &Url, headers: &[(&str, &str)]) -> Result<Answer> {
        self.send(Method::GET, url, headers, Payload::Empty)
    }

    /// Every request sent here is safe to repeat: reads, and pushes that name the old value they expect.
    pub fn send(
        &self,
        method: Method,
        url: &Url,
        headers: &[(&str, &str)],
        payload: Payload,
    ) -> Result<Answer> {
        let mut wait = Wait::new(self.patience);
        let mut renewed = false;
        loop {
            self.task.check()?;
            let token = self.session.token(self.task, self.patience)?;
            let cut = self.session.line().times_cut();
            let response = self
                .attempt(method.clone(), url, headers, payload, &token)
                .and_then(Answer::read);
            let failure = match response {
                Ok(answer)
                    if answer.status == 401
                        && !renewed
                        && self.session.renew_after_refusal(&token, self.task)? =>
                {
                    renewed = true;
                    continue;
                }
                Ok(answer) if answer.status == 401 => return Err(answer.error()),
                Ok(answer) if matches!(answer.status, 429 | 502..=504) => {
                    (answer.error(), answer.retry_after)
                }
                Ok(answer) => return Ok(answer),
                Err(e) => {
                    let failure = self.unreachable(e)?;
                    if self.session.line().times_cut() != cut {
                        continue; // another task was cancelled, and nothing is wrong with the network
                    }
                    (failure, None)
                }
            };
            wait.pause(self.task, failure.0, failure.1)?;
        }
    }

    fn attempt(
        &self,
        method: Method,
        url: &Url,
        headers: &[(&str, &str)],
        payload: Payload,
        token: &str,
    ) -> std::result::Result<Response<Body>, ureq::Error> {
        let mut request = Request::builder()
            .method(method)
            .uri(url.as_str())
            .header("Authorization", format!("Bearer {token}"))
            .header("X-Trunk-Client", client_name());
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let agent = self.session.connection();
        match payload {
            Payload::Empty if self.patience.is_zero() => {
                let soon = Some(Duration::from_secs(4));
                let request = agent
                    .configure_request(request.body(())?)
                    .timeout_resolve(soon)
                    .timeout_connect(soon)
                    .timeout_recv_response(soon);
                agent.run(request.build())
            }
            Payload::Empty => agent.run(request.body(())?),
            Payload::Json(value) => agent.run(
                request
                    .header("Content-Type", "application/json")
                    .body(value.to_string())?,
            ),
            Payload::Push(head, pack) => {
                let (total, sent) = ((head.len() + pack.len()) as u64, AtomicU64::new(0));
                let report = |bytes| {
                    self.task.step(
                        Stage::Sending,
                        sent.fetch_add(bytes, Ordering::Relaxed) + bytes,
                        total,
                    )
                };
                let mut body = Counted {
                    inner: Cursor::new(head).chain(Cursor::new(pack)),
                    task: self.task,
                    report: &report,
                };
                let request = request
                    .header("Content-Type", "application/x-trunk-push")
                    .header("Content-Length", total);
                let request =
                    agent.configure_request(request.body(SendBody::from_reader(&mut body))?);
                agent.run(request.timeout_per_read(Some(VERDICT)).build())
            }
        }
    }

    /// Where a link in an answer leads, and whether it needs the session: a path is on this API, a full address is signed
    /// and must never see the session.
    pub fn address(&self, link: &str) -> Result<(Url, bool)> {
        if link.starts_with('/') {
            return Ok((self.url(link)?, true));
        }
        let address = Url::parse(link)
            .ok()
            .filter(|url| url.scheme() == "https" || cfg!(feature = "development-api"));
        Ok((
            address.ok_or("Eng Academi sent an address that is not valid.")?,
            false,
        ))
    }

    /// Send one part of an upload, once.
    pub fn put(
        &self,
        url: &Url,
        token: Option<&str>,
        body: &mut dyn Read,
        size: u64,
    ) -> std::result::Result<Answer, ureq::Error> {
        let mut request = Request::builder()
            .method(Method::PUT)
            .uri(url.as_str())
            .header("Content-Length", size);
        if let Some(token) = token {
            request = request
                .header("Authorization", format!("Bearer {token}"))
                .header("X-Trunk-Client", client_name());
        }
        self.session
            .connection()
            .run(request.body(SendBody::from_reader(body))?)
            .and_then(Answer::read)
    }

    /// Sort a failed connection into one that may work in a moment and one that never will.
    pub fn unreachable(&self, error: ureq::Error) -> Result<Error> {
        self.task.check()?;
        explain(error)
    }
}

/// Err when trying again cannot help.
pub(crate) fn explain(error: ureq::Error) -> Result<Error> {
    unanswered("Eng Academi", error)
}

/// The same for a service with another name.
pub(crate) fn unanswered(who: &str, error: ureq::Error) -> Result<Error> {
    let untrusted = match &error {
        ureq::Error::Rustls(reason) => Some(reason),
        ureq::Error::Io(e) => e
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<rustls::Error>()),
        _ => None,
    };
    match untrusted {
        Some(rustls::Error::InvalidCertificate(reason)) => {
            return Err(format!(
                "The connection to {who} is not trusted ({reason:?}). Check that this computer's clock is right. If your network inspects traffic, set SSL_CERT_FILE to the certificate your administrator gives you."
            )
            .into());
        }
        Some(rustls::Error::General(reason)) if reason.contains("CA certificates") => {
            return Err("This computer has no list of trusted certificates. Install the package ca-certificates, or set SSL_CERT_FILE to a file that has them.".into());
        }
        _ => {}
    }
    match &error {
        ureq::Error::InvalidProxyUrl => Err("The proxy address in this computer's settings is not valid.".into()),
        ureq::Error::BodyExceedsLimit(_) => Err(format!("The answer of {who} was too large to read.").into()),
        _ => Ok(Error::new(Kind::Offline, format!("{who} cannot be reached. Check your connection. Your work is saved on this computer."))),
    }
}

/// Whether the service may have acted on a request that brought no answer.
pub(crate) fn may_have_arrived(error: &ureq::Error) -> bool {
    use std::io::ErrorKind::{ConnectionRefused, HostUnreachable, NetworkDown, NetworkUnreachable};
    match error {
        ureq::Error::Protocol(_) => true,
        ureq::Error::Timeout(limit) => {
            !matches!(limit, ureq::Timeout::Resolve | ureq::Timeout::Connect)
        }
        ureq::Error::Io(e) => !matches!(
            e.kind(),
            ConnectionRefused | HostUnreachable | NetworkDown | NetworkUnreachable
        ),
        _ => false,
    }
}

/// Show a page in the person's browser. Whether that worked: without a browser, they open it on any device.
pub(crate) fn open_page(address: &str) -> bool {
    if cfg!(feature = "development-api") {
        return false; // tests must not open pages on a developer's screen
    }
    let quiet = webbrowser::BrowserOptions::new()
        .with_suppress_output(true)
        .clone();
    let page = Url::parse(address).is_ok_and(|page| page.scheme() == "https");
    page && webbrowser::open_browser_with_options(webbrowser::Browser::Default, address, &quiet)
        .is_ok()
}

/// Exponential pauses with full jitter, so that a class of students does not come back in step.
pub(crate) struct Wait {
    until: Instant,
    tries: u32,
}

impl Wait {
    pub fn new(patience: Duration) -> Self {
        Self {
            until: Instant::now() + patience,
            tries: 0,
        }
    }

    /// Sleep before the next attempt, or give `reason` back when there is no time left for one.
    pub fn pause(&mut self, task: &Task, reason: Error, at_least: Option<u64>) -> Result<()> {
        let most = Duration::from_millis(500 << self.tries.min(6)).min(Duration::from_secs(20));
        let pause = most.mul_f64(random()).max(Duration::from_millis(50))
            + Duration::from_secs(at_least.unwrap_or(0));
        self.tries += 1;
        if Instant::now() + pause > self.until {
            return Err(reason);
        }
        task.tell(&Progress::Waiting {
            reason: reason.message().to_owned(),
            seconds: pause.as_secs().max(1),
        });
        task.sleep(pause)
    }
}

/// Between 0 and 1. The standard library seeds its hash maps from the system's random source.
pub(crate) fn random() -> f64 {
    let bits = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    (bits >> 11) as f64 / (1u64 << 53) as f64
}

/// Reports how much of a body has been handed to the connection.
pub(crate) struct Counted<'a, R> {
    pub inner: R,
    pub task: &'a Task,
    pub report: &'a (dyn Fn(u64) + Sync),
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.task.is_cancelled() {
            return Err(std::io::ErrorKind::ConnectionAborted.into());
        }
        let read = self.inner.read(buf)?;
        (self.report)(read as u64);
        Ok(read)
    }
}

/// A request without a session: signing in, renewing and signing out.
pub(crate) fn post(
    agent: &Agent,
    base: &Url,
    path: &str,
    body: &Value,
) -> std::result::Result<Answer, ureq::Error> {
    let url = base
        .join(path)
        .map_err(|_| ureq::Error::BadUri(path.to_owned()))?;
    let request = Request::builder()
        .method(Method::POST)
        .uri(url.as_str())
        .header("Content-Type", "application/json")
        .header("X-Trunk-Client", client_name())
        .body(body.to_string())?;
    agent.run(request).and_then(Answer::read)
}
