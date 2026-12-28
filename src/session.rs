//! Who is signed in. Reading a session needs no network, and a network failure never ends one.
use crate::{
    account::{api_base, DEFAULT_API},
    api,
    error::{Error, Kind, Result},
    task::Task,
    time,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use keyring::Entry;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    env,
    fs::{self, File},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use url::Url;
use zeroize::Zeroizing;

const SIGN_IN: &str = "Sign in first with trunk auth login.";
const ENDED: &str = "Your session has ended. Sign in again with trunk auth login. Your work on this computer is safe.";
/// Renew this long before the end, so that a slow upload does not outlive its token.
const EARLY: i64 = 300;
const RENEWAL: Duration = Duration::from_secs(10);
/// Less than the minute in which the service repeats a lost answer.
const LOST_ANSWER: Duration = Duration::from_secs(50);

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Tokens {
    pub access: Zeroizing<String>,
    /// None for a session from Trunk 0.5 and for TRUNK_TOKEN. Those end when the access token does.
    pub refresh: Option<Zeroizing<String>>,
    pub expires_at: i64,
    pub username: String,
    #[serde(default)]
    pub user_id: Option<u64>,
}

pub struct Session {
    base: Url,
    /// None for TRUNK_TOKEN, which is never stored.
    vault: Option<Vault>,
    tokens: Mutex<Tokens>,
    line: Arc<api::Line>,
}

impl Session {
    /// The saved session, or TRUNK_TOKEN when it is set. Does not touch the network.
    pub fn restore() -> Result<Self> {
        let base = api_base()?;
        match env::var("TRUNK_TOKEN") {
            Ok(token) => return Ok(Self::new(base, None, Tokens::bare(token)?)),
            Err(env::VarError::NotUnicode(_)) => {
                return Err(Error::usage("TRUNK_TOKEN does not hold a token."))
            }
            Err(env::VarError::NotPresent) => {}
        }
        let vault = Vault::of(&base);
        let tokens = vault
            .load()?
            .ok_or_else(|| Error::new(Kind::SignIn, SIGN_IN))?;
        Ok(Self::new(base, Some(vault), tokens))
    }

    pub(crate) fn new(base: Url, vault: Option<Vault>, tokens: Tokens) -> Self {
        Self {
            line: api::Line::new(&base).into(),
            base,
            vault,
            tokens: tokens.into(),
        }
    }

    pub fn base(&self) -> &Url {
        &self.base
    }
    pub fn username(&self) -> String {
        self.tokens.lock().unwrap().username.clone()
    }
    /// Whether the session renews itself, or ends when its token does.
    pub fn renews(&self) -> bool {
        self.tokens.lock().unwrap().refresh.is_some()
    }
    pub(crate) fn is_saved(&self) -> bool {
        self.vault.is_some()
    }

    pub(crate) fn connection(&self) -> ureq::Agent {
        self.line.agent()
    }
    pub(crate) fn line(&self) -> &Arc<api::Line> {
        &self.line
    }

    /// Ask once whether the service still accepts this session, and renew it when it is due.
    pub fn check(&self, task: &Task) -> Result<()> {
        let api = api::Api::new(self, task).impatient();
        let answer = api.get(&api.url("auth/me")?, &[])?;
        if answer.status == 200 {
            Ok(())
        } else {
            Err(answer.error())
        }
    }

    /// The numeric account id, which names the folder of this account's own checkouts.
    pub(crate) fn user_id(&self, task: &Task) -> Result<u64> {
        if let Some(id) = self.tokens.lock().unwrap().user_id {
            return Ok(id);
        }
        let api = api::Api::new(self, task);
        let answer = api.get(&api.url("auth/me")?, &[])?;
        if answer.status != 200 {
            return Err(answer.error());
        }
        let id = answer.json::<Value>()?["user_id"]
            .as_u64()
            .ok_or("Eng Academi did not say which account this is.")?;
        let mut tokens = self.tokens.lock().unwrap();
        tokens.user_id = Some(id);
        if let Some(vault) = &self.vault {
            vault.save(&tokens).ok();
        }
        Ok(id)
    }

    pub(crate) fn token(&self, task: &Task, patience: Duration) -> Result<Zeroizing<String>> {
        let mut tokens = self.tokens.lock().unwrap();
        if tokens.refresh.is_some() && tokens.expires_at - EARLY < time::now() {
            match self.renew(&mut tokens, task, patience) {
                // Renewal comes early, so there may be minutes left in which the present token still works.
                Err(e) if e.kind() == Kind::Offline || e.kind() == Kind::Busy => {}
                done => done?,
            }
        }
        Ok(tokens.access.clone())
    }

    /// After a 401 for `used`: true when there is another token to try.
    pub(crate) fn renew_after_refusal(&self, used: &str, task: &Task) -> Result<bool> {
        let mut tokens = self.tokens.lock().unwrap();
        if tokens.access.as_str() != used {
            return Ok(true); // another thread was faster
        }
        if tokens.refresh.is_none() {
            return Ok(false);
        }
        self.renew(&mut tokens, task, RENEWAL)?;
        Ok(true)
    }

    /// Exchange the refresh token. It works once, so only one process at a time may do this.
    fn renew(&self, tokens: &mut Tokens, task: &Task, patience: Duration) -> Result<()> {
        let vault = self
            .vault
            .as_ref()
            .ok_or_else(|| Error::new(Kind::SignIn, ENDED))?;
        let _guard = guard()?;
        let saved = vault
            .load()?
            .ok_or_else(|| Error::new(Kind::SignIn, SIGN_IN))?;
        if saved.access != tokens.access {
            *tokens = saved; // another process renewed it, or somebody signed in again
            return Ok(());
        }
        let refresh = saved
            .refresh
            .as_ref()
            .ok_or_else(|| Error::new(Kind::SignIn, ENDED))?;
        let (mut wait, mut lost) = (api::Wait::new(patience.min(RENEWAL)), false);
        let answer = loop {
            let (reason, arrived) = match api::post(
                &self.connection(),
                &self.base,
                "auth/device/refresh",
                &json!({ "refresh_token": refresh.as_str() }),
            ) {
                Ok(answer) if matches!(answer.status, 429 | 502..=504) => (
                    answer.error(),
                    answer.status != 429 && answer.code().is_none(),
                ),
                Ok(answer) => break answer,
                Err(e) => {
                    let arrived = api::may_have_arrived(&e);
                    (api::explain(e)?, arrived)
                }
            };
            // The service may have replaced the token already. For a minute it gives the same new one again, and after
            // that it takes the old one for a stolen copy. So this request does not end without an answer.
            if arrived && !lost {
                (wait, lost) = (api::Wait::new(LOST_ANSWER), true);
            }
            wait.pause(task, reason, None)?;
        };
        match answer.status {
            200 => {}
            400..=499 => return Err(Error::new(Kind::SignIn, ENDED)),
            _ => return Err(answer.error()),
        }
        let mut fresh = Tokens::granted(&answer.json()?)?;
        fresh.user_id = tokens.user_id;
        if vault.save(&fresh).is_err() {
            task.note(
                "Your renewed session could not be saved. You may have to sign in again next time.",
            );
        }
        *tokens = fresh;
        Ok(())
    }
}

impl Tokens {
    /// A token on its own. What it says about itself is only used to show a name and an end, never trusted.
    pub fn bare(token: String) -> Result<Self> {
        let access = Zeroizing::new(token);
        if access.is_empty()
            || access.len() > 16 * 1024
            || !access.bytes().all(|c| c.is_ascii_graphic())
        {
            return Err(Error::usage("This is not a token from Eng Academi."));
        }
        let claims: Value = access
            .split('.')
            .nth(1)
            .and_then(|part| URL_SAFE_NO_PAD.decode(part.trim_end_matches('=')).ok())
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default();
        Ok(Self {
            refresh: None,
            expires_at: claims["exp"].as_i64().unwrap_or(i64::MAX),
            username: crate::project::plain(claims["sub"].as_str().unwrap_or_default()),
            user_id: None,
            access,
        })
    }

    /// The answer to a sign-in or a renewal.
    pub fn granted(answer: &Value) -> Result<Self> {
        let text = |name: &str| answer[name].as_str().map(|s| Zeroizing::new(s.to_owned()));
        let (Some(access), Some(refresh), Some(username)) = (
            text("access_token"),
            text("refresh_token"),
            answer["username"].as_str(),
        ) else {
            return Err(
                "Eng Academi's sign-in answer could not be read. Update Trunk and try again."
                    .into(),
            );
        };
        Ok(Self {
            access,
            refresh: Some(refresh),
            expires_at: time::now() + answer["expires_in"].as_i64().unwrap_or(3600),
            username: crate::project::plain(username),
            user_id: None,
        })
    }
}

/// Where this account keeps its session: the system's credential store, or a private file on a Linux computer
/// that runs none.
pub(crate) struct Vault {
    base: Url,
    file: PathBuf,
    /// Tests use the file alone, so they never touch a person's credential store.
    file_only: bool,
}

impl Vault {
    pub fn of(base: &Url) -> Self {
        let given =
            env::var_os("TRUNK_CREDENTIAL_FILE").filter(|_| cfg!(feature = "development-api"));
        Self {
            file_only: given.is_some(),
            file: given.map(PathBuf::from).unwrap_or_else(|| {
                data_folder().join(if base.as_str().starts_with(DEFAULT_API) {
                    "session.json"
                } else {
                    "session-development.json"
                })
            }),
            base: base.clone(),
        }
    }

    /// Where the session is, in words.
    pub fn place(&self) -> String {
        if self.file_only || self.file.exists() {
            self.file.display().to_string()
        } else {
            "this computer's credential store".into()
        }
    }

    fn entry(&self, service: &str) -> Result<Entry, keyring::Error> {
        Entry::new(service, self.base.as_str())
    }

    pub fn load(&self) -> Result<Option<Tokens>> {
        if let Ok(bytes) = fs::read(&self.file) {
            if let Ok(tokens) = serde_json::from_slice(&Zeroizing::new(bytes)) {
                return Ok(Some(tokens));
            }
        }
        if self.file_only {
            return Ok(None);
        }
        match self
            .entry("Eng Academi Trunk session")
            .and_then(|e| e.get_secret())
        {
            Ok(secret) => return Ok(serde_json::from_slice(&Zeroizing::new(secret)).ok()),
            Err(keyring::Error::NoEntry) => {}
            Err(_) if cfg!(target_os = "linux") => return Ok(None),
            Err(e) => {
                return Err(Error::new(
                    Kind::SignIn,
                    format!(
                    "This computer's credential store did not open ({e}). Unlock it and try again."
                ),
                ))
            }
        }
        // A session of Trunk 0.5 lasts an hour. One that is still good saves a sign-in today.
        let old = self
            .entry("Eng Academi Trunk")
            .and_then(|e| e.get_password());
        Ok(old
            .ok()
            .and_then(|token| Tokens::bare(token).ok())
            .filter(|tokens| tokens.expires_at > time::now()))
    }

    /// Returns the file when the session had to go into one.
    pub fn save(&self, tokens: &Tokens) -> Result<Option<PathBuf>> {
        let secret = Zeroizing::new(serde_json::to_vec(tokens).expect("plain data"));
        if !self.file_only {
            match self.entry("Eng Academi Trunk session").and_then(|e| e.set_secret(&secret)) {
                Ok(()) => {
                    fs::remove_file(&self.file).ok();
                    return Ok(None);
                }
                Err(_) if cfg!(target_os = "linux") => {}
                Err(e) => return Err(format!("This computer's credential store did not accept your session ({e}). Unlock it and try again.").into()),
            }
        }
        let folder = self.file.parent().expect("a file in a folder");
        fs::create_dir_all(folder)?;
        // Temporary files are private to the account from the start, so the secret is never readable by others.
        let mut part = tempfile::NamedTempFile::new_in(folder)?;
        std::io::Write::write_all(&mut part, &secret)?;
        part.persist(&self.file).map_err(|e| e.error)?;
        Ok(Some(self.file.clone()))
    }

    pub fn forget(&self) -> Result<()> {
        if let Err(e) = fs::remove_file(&self.file) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(e.into());
            }
        }
        if self.file_only {
            return Ok(());
        }
        for service in ["Eng Academi Trunk session", "Eng Academi Trunk"] {
            match self.entry(service).and_then(|e| e.delete_credential()) {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(_) if cfg!(target_os = "linux") => {}
                Err(e) => return Err(format!("This computer's credential store did not open ({e}), so your session is still in it. Unlock it and sign out again.").into()),
            }
        }
        Ok(())
    }
}

/// Where Trunk keeps what belongs to this account and to no project.
/// Where Trunk keeps what belongs to this person on this computer.
pub fn data_folder() -> PathBuf {
    let home = || env::home_dir().unwrap_or_default();
    let base = if cfg!(windows) {
        env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join("AppData/Local"))
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home().join(".local/share"))
    };
    base.join("Eng Academi/Trunk")
}

fn guard() -> Result<File> {
    fs::create_dir_all(data_folder())?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data_folder().join("session.lock"))?;
    let until = Instant::now() + Duration::from_secs(30);
    while let Err(fs::TryLockError::WouldBlock) = file.try_lock() {
        if Instant::now() > until {
            return Err(Error::new(
                Kind::Busy,
                "Another Trunk command is renewing your session. Try again in a moment.",
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(file)
}
