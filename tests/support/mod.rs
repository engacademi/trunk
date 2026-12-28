//! The compiled client in an environment of its own, and a loopback account service.
#![allow(dead_code)]
#[cfg(feature = "development-api")]
pub mod boxes;
#[cfg(feature = "development-api")]
pub mod service;
#[cfg(feature = "development-api")]
pub mod world;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::Command,
    sync::OnceLock,
    thread,
    time::Duration,
};

/// Neither the developer's Git settings nor their account may change what a test sees.
pub fn isolated(program: &str) -> Command {
    static HOME: OnceLock<tempfile::TempDir> = OnceLock::new();
    let home = HOME.get_or_init(|| tempfile::tempdir().unwrap()).path();
    let mut cmd = Command::new(program);
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if name.starts_with("GIT_") || name.starts_with("TRUNK_") || name.starts_with("XDG_") {
            cmd.env_remove(key);
        }
    }
    cmd.env("HOME", home)
        .env("USERPROFILE", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LANG", "C.UTF-8");
    cmd
}

/// A computer without an account and without a network: every request would fail.
pub fn offline() -> Command {
    offline_as(env!("CARGO_BIN_EXE_trunk"))
}

/// The same for another program, which runs Trunk.
pub fn offline_as(program: &str) -> Command {
    let mut cmd = isolated(program);
    cmd.env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env("NO_PROXY", "");
    cmd
}

/// Stock Git, for setting a scene and for checking what Trunk did.
pub fn git(dir: &Path, args: &[&str]) -> std::process::Output {
    isolated("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

pub const TOKEN: &str = "fixture-bearer";
pub fn cli() -> Command {
    let mut cmd = isolated(env!("CARGO_BIN_EXE_trunk"));
    cmd.env("TRUNK_TOKEN", TOKEN).env("TRUNK_API_URL", api());
    cmd
}

pub fn api() -> &'static str {
    static API: OnceLock<String> = OnceLock::new();
    API.get_or_init(|| {
        let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let api = format!("http://{}", socket.local_addr().unwrap());
        thread::spawn(move || {
            for conn in socket.incoming().flatten() {
                handle(conn);
            }
        });
        api
    })
}

fn handle(mut conn: TcpStream) {
    conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut reader = BufReader::new(&conn);
    let mut request = String::new();
    if reader.read_line(&mut request).unwrap() == 0 {
        return;
    }
    let mut auth = String::new();
    let mut size = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            match name.to_ascii_lowercase().as_str() {
                "authorization" => auth = value.trim().to_owned(),
                "content-length" => size = value.trim().parse().unwrap(),
                _ => {}
            }
        }
    }
    assert!(size <= 32_768);
    let mut body = vec![0; size];
    reader.read_exact(&mut body).unwrap();
    let (status, json) = if request.starts_with("GET /auth/me ") {
        match auth.as_str() {
            "Bearer fixture-bearer" => (
                "200 OK",
                r#"{"user_id":17,"user_name":"reviewer","is_active":true}"#,
            ),
            "Bearer inactive" => (
                "200 OK",
                r#"{"user_id":17,"user_name":"reviewer","is_active":false}"#,
            ),
            "Bearer no-identity" => ("200 OK", r#"{"user_name":"reviewer"}"#),
            "Bearer redirect" => ("307 Temporary Redirect", ""),
            _ => ("401 Unauthorized", "{}"),
        }
    } else if request.starts_with("GET /community/projects/mine") && auth == "Bearer fixture-bearer"
    {
        match request.split_whitespace().nth(1).unwrap_or_default() {
            "/community/projects/mine" => (
                "200 OK",
                r#"{"items":[{"slug":"mech","title":"Mounting flange","role":"editor"}],"next_cursor":"more=="}"#,
            ),
            "/community/projects/mine?cursor=more%3D%3D" => (
                "200 OK",
                r#"{"items":[{"slug":"clock","title":"Clock","role":"owner"}],"next_cursor":null}"#,
            ),
            "/community/projects/mine?q=Filter+%26+PCB&archived=true" => {
                ("200 OK", r#"{"items":[],"next_cursor":null}"#)
            }
            _ => ("422 Unprocessable Entity", "{}"),
        }
    } else if request.starts_with("GET /community/projects/") && auth == "Bearer fixture-bearer" {
        match request.split_whitespace().nth(1).unwrap_or_default() {
            "/community/projects/mech/folders" => (
                "200 OK",
                r#"{"items":[{"id":12,"simulation_branch":"tune","simulation_state":"active","simulation_sources":["main","bias"],"simulation_creator":{"id":17,"name":"Ada"}},{"id":11,"simulation_branch":"old","simulation_state":"merged"},{"id":10}],"next_cursor":10}"#,
            ),
            "/community/projects/mech/folders?before=10" => (
                "200 OK",
                r#"{"items":[{"id":7,"simulation_branch":"main","simulation_sources":[]},{"id":4,"simulation_branch":"abandoned","simulation_state":"closed"}],"next_cursor":null}"#,
            ),
            "/community/projects/mech/files?folder=12" => (
                "200 OK",
                r#"{"items":[{"id":1,"name":"tune.csv","size":800,"version":3}],"next_cursor":null}"#,
            ),
            "/community/projects/mech/files" => (
                "200 OK",
                r#"{"items":[{"id":2,"name":"model.stl","size":4096,"version":2}],"next_cursor":112}"#,
            ),
            "/community/projects/mech/files?before=112" => {
                ("200 OK", r#"{"items":[],"next_cursor":null}"#)
            }
            "/community/projects/mech/files?before=4" => {
                ("200 OK", r#"{"items":[],"next_cursor":4}"#)
            }
            "/community/projects/mech/workspace" => (
                "200 OK",
                r#"{"slug":"mech","role":"editor","title":"Mounting flange","summary":"Machined adapter","lifecycle":"active","archived":false}"#,
            ),
            "/community/projects/forbidden/workspace" => ("403 Forbidden", "{}"),
            "/community/projects/expired/workspace" => ("401 Unauthorized", "{}"),
            "/community/projects/retry/workspace" => ("429 Too Many Requests", "{}"),
            "/community/projects/mixed/workspace" => (
                "200 OK",
                r#"{"slug":"other","role":"editor","title":"Other","summary":"","lifecycle":"draft","archived":false}"#,
            ),
            _ => ("404 Not Found", "{}"),
        }
    } else if request.starts_with("POST /auth/token ") {
        let fields: Vec<_> = url::form_urlencoded::parse(&body).collect();
        if fields.as_slice()
            == [
                ("username".into(), "reviewer".into()),
                ("password".into(), "test & = ✓".into()),
            ]
        {
            (
                "200 OK",
                r#"{"access_token":"fixture-bearer","token_type":"bearer"}"#,
            )
        } else {
            ("401 Unauthorized", "{}")
        }
    } else {
        ("404 Not Found", "{}")
    };
    write!(conn,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nLocation: /redirected\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",json.len()).unwrap();
}
