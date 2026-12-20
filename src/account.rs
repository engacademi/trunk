use crate::remote::SessionCredential;
use keyring::{Entry, Error as KeyringError};
use serde::Deserialize;
use std::ffi::OsString;
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use url::Url;
use zeroize::Zeroizing;

pub const DEFAULT_API: &str = "https://engacademiweb-production.up.railway.app";
const SIGN_IN: &str = "Sign in to Eng Academi with trunk auth login.";
const SIZE_LIMIT: u64 = 32 * 1024;

pub fn api_base() -> Result<Url, String> {
    let value = std::env::var("TRUNK_API_URL").unwrap_or_else(|_| DEFAULT_API.to_owned());
    checked_base(&value)
}

fn checked_base(value: &str) -> Result<Url, String> {
    let base = Url::parse(value).map_err(|_| "Invalid account API URL.")?;
    let hosted = base.as_str() == format!("{DEFAULT_API}/");
    let development = cfg!(feature = "development-api")
        && base.scheme() == "http"
        && matches!(base.host_str(), Some("127.0.0.1" | "[::1]"))
        && base.port().is_some()
        && base.path() == "/";
    if !(hosted || development)
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
    {
        return Err("This client requires the Eng Academi account service.".into());
    }
    Ok(base)
}

fn entry(base: &Url) -> Result<Entry, String> {
    Entry::new("Eng Academi Trunk", base.as_str())
        .map_err(|_| "Could not open the operating system credential store.".into())
}

pub(crate) fn agent(base: &Url) -> ureq::Agent {
    let mut cfg = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(12)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        );
    if base.scheme() == "http" {
        cfg = cfg.proxy(None);
    }
    cfg.build().new_agent()
}

fn body(response: &mut ureq::http::Response<ureq::Body>) -> Result<Zeroizing<Vec<u8>>, String> {
    match response.status().as_u16() {
        200 => response
            .body_mut()
            .with_config()
            .limit(SIZE_LIMIT)
            .read_to_vec()
            .map(Zeroizing::new)
            .map_err(|_| "Could not read the account response.".into()),
        401 | 403 => Err(format!(
            "The account service rejected these credentials. {SIGN_IN}"
        )),
        429 => Err("Too many sign-in attempts. Try again later.".into()),
        status => Err(format!(
            "Eng Academi account service returned HTTP {status}."
        )),
    }
}

#[derive(Deserialize)]
struct Profile {
    user_id: u64,
    user_name: String,
    is_active: bool,
}

fn profile(base: &Url, token: &str) -> Result<Profile, String> {
    if token.is_empty() || token.len() > 16 * 1024 || !token.bytes().all(|c| c.is_ascii_graphic()) {
        return Err("Invalid account token.".into());
    }
    let endpoint = base
        .join("auth/me")
        .map_err(|_| "Invalid account endpoint.")?;
    let mut resp = agent(base)
        .get(endpoint.as_str())
        .header("Authorization", format!("Bearer {token}"))
        .call()
        .map_err(|_| "Cannot verify your account. Check the network and retry.".to_owned())?;
    let user: Profile =
        serde_json::from_slice(&body(&mut resp)?).map_err(|_| "Unrecognized account response.")?;
    if !user.is_active
        || user.user_id == 0
        || user.user_name.trim().is_empty()
        || user.user_name.chars().any(char::is_control)
    {
        return Err("An active Eng Academi account is required.".into());
    }
    Ok(user)
}

fn verified(
    base: &Url,
    token: Zeroizing<String>,
    saved: bool,
) -> Result<SessionCredential, String> {
    let user = profile(base, &token)?;
    Ok(SessionCredential::verified(
        base.clone(),
        token,
        user.user_id,
        user.user_name,
        saved,
    ))
}

fn saved_token(base: &Url) -> Result<Zeroizing<String>, String> {
    entry(base)?
        .get_password()
        .map(Zeroizing::new)
        .map_err(|e| match e {
            KeyringError::NoEntry => SIGN_IN.to_owned(),
            _ => format!("Could not read the OS credential store. {SIGN_IN}"),
        })
}

pub(crate) fn verify_session(cred: &SessionCredential) -> Result<(), String> {
    // Another process may have signed out, or replaced the saved account.
    let active = if cred.saved() {
        saved_token(cred.base())?
    } else {
        Zeroizing::new(std::env::var("TRUNK_TOKEN").map_err(|_| SIGN_IN)?)
    };
    if active.as_str() != cred.token() {
        return Err("The active login changed. Sign in again.".into());
    }
    let user = profile(cred.base(), &active)?;
    if user.user_id != cred.user_id() {
        return Err("Account identity changed. Sign in again.".into());
    }
    Ok(())
}

/// Restore the session for the selected trusted server, verifying it online before use.
pub fn restore() -> Result<SessionCredential, String> {
    let base = api_base()?;
    match std::env::var("TRUNK_TOKEN") {
        Ok(token) => verified(&base, Zeroizing::new(token), false),
        Err(std::env::VarError::NotPresent) => verified(&base, saved_token(&base)?, true),
        Err(_) => Err("Invalid TRUNK_TOKEN environment value.".into()),
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    token_type: String,
}

pub fn login(username: &str, password: Zeroizing<String>) -> Result<SessionCredential, String> {
    let base = api_base()?;
    if username.trim().is_empty() || password.is_empty() {
        return Err("Enter a username and password.".into());
    }
    let form = Zeroizing::new(
        url::form_urlencoded::Serializer::new(String::new())
            .append_pair("username", username.trim())
            .append_pair("password", &password)
            .finish(),
    );
    let mut response = agent(&base)
        .post(
            base.join("auth/token")
                .map_err(|_| "Invalid account endpoint.")?
                .as_str(),
        )
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(form.as_str())
        .map_err(|_| "Could not contact the Eng Academi account service.")?;
    drop(form);
    drop(password);
    let token: TokenResponse =
        serde_json::from_slice(&body(&mut response)?).map_err(|_| "Invalid sign-in response.")?;
    if !token.token_type.eq_ignore_ascii_case("bearer") {
        return Err("Unsupported sign-in response.".into());
    }
    save(&base, Zeroizing::new(token.access_token))
}

pub fn login_token(token: Zeroizing<String>) -> Result<SessionCredential, String> {
    save(&api_base()?, token)
}

fn save(base: &Url, token: Zeroizing<String>) -> Result<SessionCredential, String> {
    let session = verified(base, token, true)?;
    entry(base)?.set_password(session.token()).map_err(|_| "Could not save the session to the OS credential store. Unlock the store and try again. For automation use TRUNK_TOKEN.")?;
    Ok(session)
}

pub fn logout() -> Result<(), String> {
    match entry(&api_base()?)?.delete_credential() {
        Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
        Err(_) => Err("Could not remove the saved session from the OS credential store.".into()),
    }
}

fn stdin_secret() -> Result<Zeroizing<String>, String> {
    let mut value = Zeroizing::new(String::new());
    io::stdin()
        .lock()
        .take(16 * 1024 + 2)
        .read_line(&mut value)
        .map_err(|_| "Could not read sign-in input.")?;
    while value.ends_with(['\r', '\n']) {
        value.pop();
    }
    if value.len() > 16 * 1024 || value.is_empty() {
        return Err("Empty or oversized sign-in input.".into());
    }
    Ok(value)
}

pub fn command(args: &[OsString]) -> Result<String, String> {
    let words = args
        .iter()
        .map(|s| s.to_str().ok_or("Invalid auth argument."))
        .collect::<Result<Vec<_>, _>>()?;
    let usage="Usage: trunk auth login [--username NAME [--password-stdin] | --token-stdin] | status | logout";
    match words.as_slice() {
        ["status"] => Ok(format!("Signed in as {}.\n", restore()?.username())),
        ["logout"] => {
            logout()?;
            if std::env::var_os("TRUNK_TOKEN").is_some() {
                Ok("Saved session cleared. Unset TRUNK_TOKEN in this terminal to finish signing out.\n".into())
            } else {
                Ok("Signed out of Trunk.\n".into())
            }
        }
        ["login", "--token-stdin"] => Ok(format!(
            "Signed in as {}.\n",
            login_token(stdin_secret()?)?.username()
        )),
        ["login", rest @ ..] => {
            let (name, pipe) = match rest {
                [] if io::stdin().is_terminal() => {
                    eprint!("Eng Academi username: ");
                    io::stderr().flush().map_err(|e| e.to_string())?;
                    let mut s = String::new();
                    io::stdin().read_line(&mut s).map_err(|e| e.to_string())?;
                    (s.trim().to_owned(), false)
                }
                ["--username", name] => (name.to_string(), false),
                ["--username", name, "--password-stdin"] => (name.to_string(), true),
                _ => return Err(usage.into()),
            };
            let password = if pipe {
                stdin_secret()?
            } else {
                Zeroizing::new(
                    rpassword::prompt_password("Password: ")
                        .map_err(|_| "Could not read password from terminal.")?,
                )
            };
            Ok(format!(
                "Signed in as {}.\n",
                login(&name, password)?.username()
            ))
        }
        ["--help"] | ["help"] | [] => Ok(format!("{usage}\n")),
        _ => Err(usage.into()),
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
