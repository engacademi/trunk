use crate::local::git_command;
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use url::Url;

const LINK_KEY: &str = "trunk.projectUrl";

fn run(command: &mut Command) -> Result<String, String> {
    let output = command
        .output()
        .map_err(|e| format!("Cannot run Git: {e}"))?;
    if !output.status.success() {
        let detail = [output.stdout, output.stderr].concat();
        return Err(String::from_utf8_lossy(&detail).trim().to_string());
    }
    let mut message = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if message.is_empty() {
        message = String::from_utf8_lossy(&output.stderr).trim().to_string();
    }
    Ok(message)
}

pub(crate) fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 180
        && slug.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

pub(crate) fn endpoint(base: &str, slug: &str) -> Result<Url, String> {
    if !valid_slug(slug) {
        return Err("Use the project slug from its Eng Academi URL.".into());
    }
    let mut url = Url::parse(base).map_err(|_| "Enter a valid Eng Academi API base URL.")?;
    validate_url(&url)?;
    url.path_segments_mut()
        .map_err(|_| "Invalid API base URL.")?
        .pop_if_empty()
        .extend(["community", "projects", slug, "trunk.git"]);
    Ok(url)
}

fn validate_url(url: &Url) -> Result<(), String> {
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (url.scheme() == "http" && loopback))
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some()
    {
        return Err("Use an HTTPS API URL without credentials, query or fragment. HTTP is supported on loopback for development.".into());
    }
    Ok(())
}

/// Verified identity and bearer restricted to project endpoints on the issuing API.
pub struct SessionCredential {
    api_base: Url,
    token: zeroize::Zeroizing<String>,
    user_id: u64,
    saved: bool,
    username: String,
    valid: std::sync::atomic::AtomicBool,
}

impl SessionCredential {
    pub(crate) fn verified(
        api_base: Url,
        token: zeroize::Zeroizing<String>,
        user_id: u64,
        username: String,
        saved: bool,
    ) -> Self {
        Self {
            api_base,
            token,
            user_id,
            saved,
            username,
            valid: true.into(),
        }
    }

    pub fn base(&self) -> &Url {
        &self.api_base
    }
    pub(crate) fn saved(&self) -> bool {
        self.saved
    }
    pub fn username(&self) -> &str {
        &self.username
    }
    pub(crate) fn user_id(&self) -> u64 {
        self.user_id
    }
    pub(crate) fn token(&self) -> &str {
        &self.token
    }
    pub fn is_valid(&self) -> bool {
        self.valid.load(std::sync::atomic::Ordering::Acquire)
    }
    pub fn invalidate(&self) {
        self.valid
            .store(false, std::sync::atomic::Ordering::Release);
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.is_valid() {
            return Err("Sign in to Eng Academi again.".into());
        }
        let verified = crate::account::verify_session(self);
        if verified.is_err() {
            self.invalidate();
        }
        verified?;
        if !self.is_valid() {
            return Err("Sign in to Eng Academi again.".into());
        }
        Ok(())
    }

    fn for_endpoint(&self, url: &Url) -> Result<&str, String> {
        let slug = url
            .path_segments()
            .and_then(|mut s| s.nth_back(1))
            .unwrap_or("");
        if endpoint(self.api_base.as_str(), slug)?.as_str() != url.as_str() {
            return Err("This project belongs to a different API. Sign in to its server.".into());
        }
        Ok(&self.token)
    }
}

fn transport(root: &Path, url: &Url, session: &SessionCredential) -> Result<Command, String> {
    let token = session.for_endpoint(url)?;
    let mut cmd = git_command(root);
    cmd.env_remove("TRUNK_TOKEN")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", url.scheme())
        .env("GIT_CONFIG_COUNT", "1")
        .env(
            "GIT_CONFIG_KEY_0",
            format!("http.{}.extraHeader", url.as_str()),
        )
        .env(
            "GIT_CONFIG_VALUE_0",
            format!("Authorization: Bearer {token}"),
        )
        .args([
            "-c",
            "http.followRedirects=false",
            "-c",
            "credential.helper=",
            "-c",
            "http.sslVerify=true",
        ])
        .env_remove("GIT_SSL_NO_VERIFY");
    Ok(cmd)
}

pub(crate) fn linked_url(root: &Path) -> Result<Option<Url>, String> {
    let output = git_command(root)
        .args(["config", "--local", "--get", LINK_KEY])
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.code() == Some(1) {
        return Ok(None);
    }
    if !output.status.success() {
        return Err("Cannot read the project's Git configuration.".into());
    }
    let value = String::from_utf8(output.stdout)
        .map_err(|_| "Invalid project URL in Git configuration.")?;
    let url = Url::parse(value.trim()).map_err(|_| "Invalid linked project URL.")?;
    validate_url(&url)?;
    Ok(Some(url))
}

pub fn execute(
    root: &Path,
    args: &[OsString],
    session: &SessionCredential,
) -> Result<String, String> {
    let usage = "Usage: trunk link [api-base-url] <project-slug> | push | pull | fetch";
    let command = args.first().and_then(|arg| arg.to_str()).ok_or(usage)?;
    if command == "link" && (2..=3).contains(&args.len()) {
        let url = endpoint(
            if args.len() == 3 {
                args[1].to_str().ok_or(usage)?
            } else {
                session.base().as_str()
            },
            args.last().and_then(|s| s.to_str()).ok_or(usage)?,
        )?;
        if linked_url(root)?.is_some_and(|previous| previous != url) {
            return Err("This working copy is already linked to another project. Initialize a separate directory to link that project.".into());
        }
        run(transport(root, &url, session)?.args(["ls-remote", "--heads", url.as_str()]))?;
        run(git_command(root).args(["config", "--local", LINK_KEY, url.as_str()]))?;
        return Ok(format!("Linked {url}"));
    }
    if args.len() != 1 || !matches!(command, "push" | "pull" | "fetch") {
        return Err(usage.into());
    }
    let url = linked_url(root)?
        .ok_or("First link this directory with trunk link <api-base-url> <project-slug>.")?;
    if command == "fetch" {
        run(transport(root, &url, session)?.args([
            "fetch",
            "--atomic",
            "--no-tags",
            "--no-recurse-submodules",
            url.as_str(),
            "refs/heads/*:refs/remotes/trunk/*",
        ]))?;
        let refs = run(git_command(root).args([
            "for-each-ref",
            "--format=%(refname:strip=3) %(objectname:short)",
            "refs/remotes/trunk/",
        ]))?;
        return Ok(if refs.is_empty() {
            "Project has no branches.".into()
        } else {
            refs
        });
    }
    let branch_ref = run(git_command(root).args(["symbolic-ref", "--quiet", "HEAD"]))?;
    let branch = branch_ref
        .strip_prefix("refs/heads/")
        .ok_or("Check out a local branch before syncing.")?;
    let tracking = format!("refs/remotes/trunk/{branch}");
    if command == "push" {
        let refspec = format!("{branch_ref}:{branch_ref}");
        return run(transport(root, &url, session)?.args([
            "push",
            "--no-thin",
            "--no-follow-tags",
            "--recurse-submodules=no",
            "--porcelain",
            url.as_str(),
            &refspec,
        ]));
    }
    if !run(git_command(root).args(["status", "--porcelain=v1", "--untracked-files=all"]))?
        .is_empty()
    {
        return Err("Save or move working changes before pulling.".into());
    }
    let refspec = format!("{branch_ref}:{tracking}");
    run(transport(root, &url, session)?.args([
        "fetch",
        "--no-recurse-submodules",
        "--no-tags",
        url.as_str(),
        &refspec,
    ]))?;
    let head = git_command(root)
        .args(["rev-parse", "--verify", "--quiet", "HEAD"])
        .output()
        .map_err(|error| error.to_string())?;
    if head.status.code() == Some(1) {
        // Git merge on an unborn branch uses read-tree and can replace ignored
        // local outputs. switch creates the first branch with checkout protection.
        return run(git_command(root).args([
            "switch",
            "--no-overwrite-ignore",
            "-c",
            branch,
            "--",
            &tracking,
        ]));
    }
    if !head.status.success() {
        return Err("Cannot read the current project revision.".into());
    }
    run(git_command(root).args(["merge", "--ff-only", "--no-overwrite-ignore", &tracking]))
        .map_err(|reason| format!("Fetched {tracking}. Fast-forward failed. Compare the two revisions and merge when ready.\n{reason}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_sign_in_is_bound_to_the_project_server_and_api_prefix() {
        let session = SessionCredential::verified(
            Url::parse("https://example.org/api").unwrap(),
            zeroize::Zeroizing::new("sample".into()),
            1,
            "sample".into(),
            false,
        );
        assert!(session
            .for_endpoint(&endpoint("https://example.org/api", "design").unwrap())
            .is_ok());
        for base in [
            "https://example.org/api2",
            "https://another.example/api",
            "https://example.org:444/api",
        ] {
            assert!(session
                .for_endpoint(&endpoint(base, "design").unwrap())
                .is_err());
        }
    }

    #[test]
    fn scopes_endpoints_to_project() {
        assert_eq!(
            endpoint("https://api.example.org/v1/", "motor-study")
                .unwrap()
                .as_str(),
            "https://api.example.org/v1/community/projects/motor-study/trunk.git"
        );
        assert!(endpoint("http://127.0.0.1:8000", "demo").is_ok());
        for base in [
            "http://api.example.org",
            "https://user@api.example.org",
            "https://api.example.org/?key=x",
            "file:///tmp",
        ] {
            assert!(endpoint(base, "demo").is_err());
        }
        assert!(endpoint("https://api.example.org", "../outside").is_err());
    }
}
