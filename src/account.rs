//! Signing in and out. The usual way is a short code that the person approves on the website, where they are
//! already signed in, so Trunk never sees a password.
use crate::{
    api::{self, Answer, Api, Wait},
    cli::Reply,
    error::{Error, Kind, Result},
    session::{Session, Tokens, Vault},
    task::Task,
};
use serde_json::{json, Value};
use std::{
    ffi::OsString,
    io::{self, BufRead, IsTerminal, Read},
    time::{Duration, Instant},
};
use url::Url;
use zeroize::Zeroizing;

pub const DEFAULT_API: &str = "https://engacademiweb-production.up.railway.app";
const UNKNOWN_ACCOUNT: &str = "Eng Academi did not accept this. Check the username and password. If you use Google to sign in, run trunk auth login without a username.";

pub fn api_base() -> Result<Url> {
    let value = std::env::var("TRUNK_API_URL").unwrap_or_else(|_| DEFAULT_API.to_owned());
    checked_base(&value)
}

fn checked_base(value: &str) -> Result<Url> {
    let refused =
        || Error::usage("Trunk only talks to the Eng Academi service. Unset TRUNK_API_URL.");
    let base = Url::parse(value).map_err(|_| refused())?;
    let hosted = base.as_str() == format!("{DEFAULT_API}/");
    let development = cfg!(feature = "development-api")
        && base.scheme() == "http"
        && matches!(base.host_str(), Some("127.0.0.1" | "[::1]"))
        && base.port().is_some()
        && base.path() == "/";
    let bare = base.username().is_empty()
        && base.password().is_none()
        && base.query().is_none()
        && base.fragment().is_none();
    if (hosted || development) && bare {
        Ok(base)
    } else {
        Err(refused())
    }
}

/// A sign-in that waits for the person to approve it in a browser.
pub struct SignIn {
    /// What the website asks for, such as `WDJB-MJHT`.
    pub code: String,
    /// The page to type the code into, and the same page with the code filled in.
    pub page: String,
    pub direct_page: String,
    device_code: Zeroizing<String>,
    interval: Duration,
    expires: Instant,
    base: Url,
}

impl SignIn {
    pub fn start(task: &Task) -> Result<Self> {
        let base = api_base()?;
        let about =
            json!({ "client": api::program(), "platform": api::system(), "name": computer() });
        let answer = ask(&base, "auth/device/start", &about, task)?;
        if answer.status == 404 && answer.code().is_none() {
            return Err("This Eng Academi server cannot sign you in through the browser yet. Run trunk auth login --username NAME.".into());
        }
        if answer.status != 200 {
            return Err(answer.error());
        }
        let answer: Value = answer.json()?;
        let text = |name: &str| {
            answer[name]
                .as_str()
                .map(str::to_owned)
                .ok_or("Eng Academi's sign-in answer could not be read.")
        };
        let seconds =
            |name: &str, usual: u64| Duration::from_secs(answer[name].as_u64().unwrap_or(usual));
        Ok(Self {
            code: text("user_code")?,
            page: text("verification_url")?,
            direct_page: text("verification_url_complete")?,
            device_code: Zeroizing::new(text("device_code")?),
            interval: seconds("interval", 5).max(Duration::from_secs(1)),
            expires: Instant::now() + seconds("expires_in", 600),
            base,
        })
    }

    /// Whether a browser could be started. Without one, the person opens the page on any device.
    pub fn open_browser(&self) -> bool {
        api::open_page(&self.direct_page)
    }

    /// Wait for the approval. A lost connection is only waited out.
    pub fn wait(mut self, task: &Task) -> Result<Session> {
        let agent = task.connect(&self.base);
        let body = json!({ "device_code": self.device_code.as_str() });
        loop {
            task.sleep(self.interval)?;
            let answer = match api::post(&agent, &self.base, "auth/device/token", &body) {
                Ok(answer) => answer,
                Err(e) => {
                    api::explain(e)?;
                    if Instant::now() > self.expires {
                        return Err(Error::new(Kind::Offline, "Eng Academi could not be reached before the code ended. Run trunk auth login again."));
                    }
                    continue;
                }
            };
            match answer.status {
                200 => return keep(&self.base, Tokens::granted(&answer.json()?)?, task),
                428 => {}
                429 => self.interval += Duration::from_secs(5),
                403 => {
                    return Err(Error::new(
                        Kind::SignIn,
                        "The sign-in was denied on the website.",
                    ))
                }
                410 | 404 => {
                    return Err(Error::new(
                        Kind::SignIn,
                        "The code has ended. Run trunk auth login again for a new one.",
                    ))
                }
                502..=504 => {}
                _ => return Err(answer.error()),
            }
        }
    }
}

pub fn login(username: &str, password: Zeroizing<String>, task: &Task) -> Result<Session> {
    let base = api_base()?;
    let username = username.trim();
    if username.is_empty() || password.is_empty() {
        return Err(Error::usage("Enter a username and a password."));
    }
    let body = json!({ "username": username, "password": password.as_str(), "client": api::program(), "platform": api::system(), "name": computer() });
    let answer = ask(&base, "auth/device/password", &body, task)?;
    match answer.status {
        200 => keep(&base, Tokens::granted(&answer.json()?)?, task),
        // A server that does not know this kind of session yet gives one that lasts an hour.
        404 if answer.code().is_none() => {
            let form = Zeroizing::new(
                url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("username", username)
                    .append_pair("password", &password)
                    .finish(),
            );
            let address = base
                .join("auth/token")
                .map_err(|_| "Eng Academi's address is not valid.")?;
            let mut response = api::connect(&base)
                .post(address.as_str())
                .header("Content-Type", "application/x-www-form-urlencoded")
                .send(form.as_str())
                .or_else(|e| Err(api::explain(e)?))?;
            match response.status().as_u16() {
                200 => {}
                401 | 403 => return Err(Error::new(Kind::SignIn, UNKNOWN_ACCOUNT)),
                429 => {
                    return Err(Error::new(
                        Kind::Busy,
                        "Too many sign-in attempts. Try again later.",
                    ))
                }
                status => {
                    return Err(
                        format!("Eng Academi could not sign you in (HTTP {status}).").into(),
                    )
                }
            }
            let bytes = response
                .body_mut()
                .with_config()
                .limit(64 * 1024)
                .read_to_vec()
                .map_err(|_| "Eng Academi's answer was cut off. Try again.")?;
            let answer: Value = serde_json::from_slice(&Zeroizing::new(bytes))
                .map_err(|_| "Eng Academi's sign-in answer could not be read.")?;
            login_token(
                Zeroizing::new(
                    answer["access_token"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                ),
                task,
            )
        }
        401 | 403 => Err(Error::new(Kind::SignIn, UNKNOWN_ACCOUNT)),
        _ => Err(answer.error()),
    }
}

/// Save a token that the website issued. It works until it ends and cannot be renewed.
pub fn login_token(token: Zeroizing<String>, task: &Task) -> Result<Session> {
    let base = api_base()?;
    let mut tokens = Tokens::bare(token.to_string())?;
    let session = Session::new(base.clone(), None, tokens.clone());
    let profile = check(&session, task)?;
    tokens.username = crate::project::plain(profile["user_name"].as_str().unwrap_or_default());
    tokens.user_id = profile["user_id"].as_u64();
    if tokens.username.trim().is_empty() || tokens.user_id.is_none() || profile["is_active"] != true
    {
        return Err(Error::new(
            Kind::SignIn,
            "This needs an active Eng Academi account.",
        ));
    }
    keep(&base, tokens, task)
}

fn check(session: &Session, task: &Task) -> Result<Value> {
    let api = Api::new(session, task);
    let answer = api.get(&api.url("auth/me")?, &[])?;
    if answer.status == 200 {
        answer.json()
    } else {
        Err(answer.error())
    }
}

fn keep(base: &Url, tokens: Tokens, task: &Task) -> Result<Session> {
    let vault = Vault::of(base);
    if let Some(file) = vault.save(&tokens)? {
        if !cfg!(feature = "development-api") {
            task.note(format!("No keyring is running here, so your session is kept in {}. Only your account can read it.", file.display()));
        }
    }
    Ok(Session::new(base.clone(), Some(vault), tokens))
}

/// Forget the session here, always, and end it on the server when that can be reached. Returns whether it was.
pub fn logout(task: &Task) -> Result<bool> {
    let base = api_base()?;
    let vault = Vault::of(&base);
    let refresh = vault
        .load()
        .ok()
        .flatten()
        .and_then(|tokens| tokens.refresh);
    vault.forget()?;
    let Some(refresh) = refresh else {
        return Ok(true);
    };
    let agent = task.connect(&base);
    let body = json!({ "refresh_token": refresh.as_str() });
    Ok(api::post(&agent, &base, "auth/device/logout", &body)
        .is_ok_and(|answer| answer.status < 500))
}

fn ask(base: &Url, path: &str, body: &Value, task: &Task) -> Result<Answer> {
    let agent = task.connect(base);
    let mut wait = Wait::new(Duration::from_secs(20));
    loop {
        match api::post(&agent, base, path, body) {
            Ok(answer) if matches!(answer.status, 502..=504) => {
                wait.pause(task, answer.error(), None)?
            }
            Ok(answer) => return Ok(answer),
            Err(e) => {
                task.check()?;
                wait.pause(task, api::explain(e)?, None)?
            }
        }
    }
}

/// The name people gave this computer, so they recognize it in their list of signed-in devices.
fn computer() -> String {
    let named = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else if cfg!(target_os = "macos") {
        let out = std::process::Command::new("scutil")
            .args(["--get", "ComputerName"])
            .output();
        out.ok().and_then(|out| String::from_utf8(out.stdout).ok())
    } else {
        std::fs::read_to_string("/proc/sys/kernel/hostname").ok()
    };
    named
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "This computer".into())
}

fn stdin_secret() -> Result<Zeroizing<String>> {
    let mut value = Zeroizing::new(String::new());
    io::stdin()
        .lock()
        .take(16 * 1024 + 2)
        .read_line(&mut value)?;
    while value.ends_with(['\r', '\n']) {
        value.pop();
    }
    if value.len() > 16 * 1024 || value.is_empty() {
        return Err(Error::usage("Nothing arrived on standard input."));
    }
    Ok(value)
}

const USAGE: &str = "Usage: trunk auth login | trunk auth login --username NAME [--password-stdin] | trunk auth login --token-stdin | trunk auth status | trunk auth logout";

pub(crate) fn command(args: &[OsString], task: &Task) -> Result<Reply> {
    let words = args
        .iter()
        .map(|a| crate::cli::unicode(a))
        .collect::<Result<Vec<_>>>()?;
    let welcome = |session: Session| {
        Reply::new(
            format!("Signed in as {}.\n", session.username()),
            &json!({ "username": session.username(), "renews": session.renews() }),
        )
    };
    match words.as_slice() {
        ["login"] => {
            let sign_in = SignIn::start(task)?;
            let opened = sign_in.open_browser();
            task.note(format!(
                "{} {}\nThe code is {}. Waiting for you to approve it there…",
                if opened {
                    "Your browser opens"
                } else {
                    "Open this page on any device:"
                },
                if opened {
                    &sign_in.page
                } else {
                    &sign_in.direct_page
                },
                sign_in.code
            ));
            sign_in.wait(task).map(welcome)
        }
        ["login", "--token-stdin"] => login_token(stdin_secret()?, task).map(welcome),
        ["login", "--username", name, rest @ ..] => {
            let password = match rest {
                ["--password-stdin"] => stdin_secret()?,
                [] if io::stdin().is_terminal() => {
                    Zeroizing::new(rpassword::prompt_password("Password: ")?)
                }
                [] => {
                    return Err(Error::usage(
                        "Without a terminal, give the password with --password-stdin.",
                    ))
                }
                _ => return Err(Error::usage(USAGE)),
            };
            login(name, password, task).map(welcome)
        }
        ["status"] => {
            let session = Session::restore()?;
            let api = Api::new(&session, task).impatient();
            let online = match api.get(&api.url("auth/me")?, &[]) {
                Ok(answer) if answer.status == 200 => true,
                Ok(answer) => return Err(answer.error()),
                Err(e) if matches!(e.kind(), Kind::Offline | Kind::Busy) => false,
                Err(e) => return Err(e),
            };
            let name = session.username();
            let mut text = format!(
                "Signed in as {}.\n",
                if name.is_empty() {
                    "the owner of TRUNK_TOKEN"
                } else {
                    &name
                }
            );
            if !online {
                text.push_str("Eng Academi cannot be reached right now, so this was not checked. Local work goes on as usual.\n");
            }
            if session.is_saved() && !session.renews() {
                text.push_str(
                    "This session cannot renew itself. Run trunk auth login for one that does.\n",
                );
            }
            Ok(Reply::new(
                text,
                &json!({ "username": name, "online": online, "renews": session.renews() }),
            ))
        }
        ["logout"] => {
            let told = logout(task)?;
            let mut text = "Signed out on this computer.\n".to_owned();
            if !told {
                text.push_str("Eng Academi could not be reached. To end the session there too, remove this computer under Trunk devices in your account settings.\n");
            }
            if std::env::var_os("TRUNK_TOKEN").is_some() {
                text.push_str(
                    "TRUNK_TOKEN is still set in this terminal. Unset it to finish signing out.\n",
                );
            }
            Ok(Reply::new(
                text,
                &json!({ "signed_out": true, "server_told": told }),
            ))
        }
        [] | ["help" | "--help"] => Ok(Reply::text(format!("{USAGE}\n"))),
        _ => Err(Error::usage(USAGE)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn origin_policy() {
        assert!(checked_base(DEFAULT_API).is_ok());
        for url in [
            "https://other.example",
            "https://engacademiweb-production.up.railway.app/api",
            "http://localhost:9911",
            "http://acct@127.0.0.1:9911",
            "http://127.0.0.1:9911/#x",
        ] {
            assert!(checked_base(url).is_err());
        }
        assert_eq!(
            checked_base("http://127.0.0.1:9911").is_ok(),
            cfg!(feature = "development-api")
        );
    }
}
