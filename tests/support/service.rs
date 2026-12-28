//! A small Eng Academi in this process: sync 1.0 as docs/trunk/ARCHITECTURE.md of the website describes it, with
//! Git checking every pack, and faults that a test can order.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::{Command, Stdio},
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::Duration,
};

const ZERO: &str = "0000000000000000000000000000000000000000";

#[derive(Clone, Debug)]
pub enum Fault {
    /// Do the work, then close the connection without a word.
    LoseAnswer,
    /// Close the connection without doing anything.
    Hang,
    /// Say nothing for this long, then close the connection.
    Stall(Duration),
    Status(u16, Value, Option<u64>),
    /// Send only this many bytes of a pack.
    CutPack(usize),
}

#[derive(Default)]
pub struct State {
    pub version: u64,
    pub packs: Vec<Vec<u8>>,
    pub refs: BTreeMap<String, String>,
    /// Every connection is closed without a word, as if there were no network.
    pub down: bool,
    /// Live streams that are open now.
    pub streams: usize,
    /// Why the next live streams end.
    pub endings: VecDeque<&'static str>,
    /// Faults for requests whose line contains the word, first come, first served.
    pub faults: VecDeque<(&'static str, Fault)>,
    /// `POST /community/…` for every request.
    pub log: Vec<String>,
    /// Packs above this size are links instead of part of the answer.
    pub inline: usize,
    pub damage: bool,
    /// Uploads in the order they were started. They are kept, as the service keeps them for two days.
    pub uploads: Vec<Upload>,
    pub part_size: usize,
    /// Tokens that work now, and refresh tokens with how often each was used.
    pub access: Vec<String>,
    /// Refresh tokens, and the one that replaced each.
    pub refresh: HashMap<String, Option<usize>>,
    /// More than a minute has passed since a token was replaced.
    pub later: bool,
    pub approved: bool,
    pub not_found: bool,
    pub archived: bool,
    /// What the service says the time is, for a computer whose clock is wrong.
    pub date: Option<String>,
    /// The person's file types for this project, and how often they changed.
    pub types: BTreeMap<String, String>,
    pub types_version: u64,
    pub large: super::boxes::Boxes,
}

pub struct Upload {
    size: u64,
    sum: String,
    pub parts: BTreeMap<u64, Vec<u8>>,
    pub cancelled: bool,
}

pub struct Service {
    pub address: String,
    state: Arc<Mutex<State>>,
    pub store: tempfile::TempDir,
}

pub struct Request {
    line: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

pub struct Reply(pub u16, pub Vec<(&'static str, String)>, pub Vec<u8>);

impl Reply {
    pub fn json(status: u16, value: Value) -> Self {
        Self(
            status,
            vec![("Content-Type", "application/json".into())],
            value.to_string().into_bytes(),
        )
    }
    fn problem(status: u16, code: &str, message: &str) -> Self {
        Self::json(
            status,
            json!({ "detail": { "code": code, "message": message } }),
        )
    }
}

impl Service {
    pub fn start() -> Self {
        let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = format!("http://{}", socket.local_addr().unwrap());
        let store = tempfile::tempdir().unwrap();
        assert!(super::git(store.path(), &["init", "-q", "--bare", "."])
            .status
            .success());
        let state = Arc::new(Mutex::new(State {
            inline: 128 * 1024,
            part_size: 5 << 20,
            access: vec![super::TOKEN.into()],
            ..State::default()
        }));
        let (shared, path, base) = (state.clone(), store.path().to_owned(), address.clone());
        thread::spawn(move || {
            for connection in socket.incoming().flatten() {
                let (state, path, base) = (shared.clone(), path.clone(), base.clone());
                thread::spawn(move || serve(connection, &state, &path, &base));
            }
        });
        Self {
            address,
            state,
            store,
        }
    }
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
    pub fn fault(&self, request: &'static str, fault: Fault) {
        self.state().faults.push_back((request, fault));
    }
    /// How many requests contained these words since the last call.
    pub fn requests(&self, words: &str) -> usize {
        let mut state = self.state();
        let count = state.log.iter().filter(|line| line.contains(words)).count();
        state.log.clear();
        count
    }
    pub fn git(&self, args: &[&str]) -> String {
        let out = super::git(self.store.path(), args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
}

fn read(reader: &mut BufReader<TcpStream>) -> Option<Request> {
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut headers = HashMap::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let Some((name, value)) = header.trim_end().split_once(':') else {
            break;
        };
        headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
    }
    let mut body = Vec::new();
    if let Some(size) = headers.get("content-length").and_then(|n| n.parse().ok()) {
        body.resize(size, 0);
        reader.read_exact(&mut body).ok()?;
    }
    Some(Request {
        line: line.trim_end().trim_end_matches(" HTTP/1.1").to_owned(),
        headers,
        body,
    })
}

fn serve(connection: TcpStream, state: &Mutex<State>, store: &std::path::Path, base: &str) {
    connection
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    connection.set_nodelay(true).unwrap();
    let mut out = connection.try_clone().unwrap();
    let mut reader = BufReader::new(connection);
    while let Some(request) = read(&mut reader) {
        let fault = {
            let mut state = state.lock().unwrap();
            if state.down {
                return;
            }
            state.log.push(request.line.clone());
            let next = state
                .faults
                .iter()
                .position(|(words, _)| request.line.contains(words));
            next.and_then(|n| state.faults.remove(n))
                .map(|(_, fault)| fault)
        };
        if fault.is_none() && request.line.starts_with("GET /live/") {
            assert!(
                !request.headers.contains_key("authorization"),
                "the session leaked to the live stream"
            );
            return live(&mut out, state);
        }
        let reply = match &fault {
            Some(Fault::Hang) => return,
            // A cancelled request ends on the client's own side. Not on Windows, where nothing wakes a read that waits:
            // there it ends when the service hears that nobody listens any more and closes, as every web server does.
            Some(Fault::Stall(time)) if cfg!(windows) => {
                out.set_read_timeout(Some(*time)).unwrap();
                out.read_exact(&mut [0]).ok();
                return;
            }
            Some(Fault::Stall(time)) => return thread::sleep(*time),
            Some(Fault::Status(status, body, wait)) => {
                let mut reply = Reply::json(*status, body.clone());
                reply
                    .1
                    .extend(wait.map(|seconds| ("Retry-After", seconds.to_string())));
                reply
            }
            _ => answer(&request, &mut state.lock().unwrap(), store, base),
        };
        if matches!(fault, Some(Fault::LoseAnswer)) {
            return;
        }
        let Reply(status, mut headers, body) = reply;
        headers.extend(
            state
                .lock()
                .unwrap()
                .date
                .clone()
                .map(|date| ("Date", date)),
        );
        let mut head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\n", body.len());
        headers
            .iter()
            .for_each(|(name, value)| head.push_str(&format!("{name}: {value}\r\n")));
        let send = match fault {
            Some(Fault::CutPack(size)) => &body[..size.min(body.len())],
            _ => &body[..],
        };
        if out
            .write_all((head + "\r\n").as_bytes())
            .and_then(|()| out.write_all(send))
            .is_err()
            || send.len() < body.len()
        {
            return;
        }
    }
}

/// The project's version at once and after every change, until one side closes the connection.
fn live(out: &mut TcpStream, state: &Mutex<State>) {
    let mut told = None;
    state.lock().unwrap().streams += 1;
    out.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
    )
    .ok();
    loop {
        let (version, down, end) = {
            let mut state = state.lock().unwrap();
            (state.version, state.down, state.endings.pop_front())
        };
        let mut words = String::from(": still here\n\n");
        if told != Some(version) {
            let name = if told.is_some() { "change" } else { "hello" };
            words += &format!("event: {name}\nid: {version}\ndata: {{\"version\":{version}}}\n\n");
            told = Some(version);
        }
        if let Some(reason) = end {
            words += &format!("event: end\ndata: {{\"reason\":\"{reason}\"}}\n\n");
        }
        if down || out.write_all(words.as_bytes()).is_err() || end.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    state.lock().unwrap().streams -= 1;
}

fn answer(request: &Request, state: &mut State, store: &std::path::Path, base: &str) -> Reply {
    let (method, target) = request.line.split_once(' ').unwrap();
    let url = url::Url::parse(&format!("http://x{target}")).unwrap();
    let query: HashMap<String, String> = url.query_pairs().into_owned().collect();
    let body = || serde_json::from_slice::<Value>(&request.body).unwrap_or_default();
    if url.path() == "/latest.json" {
        return Reply::json(200, json!({ "version": "99.0.0" }));
    }
    if let Some(step) = url.path().strip_prefix("/auth/device/") {
        return sign_in(step, &body(), state);
    }
    if let Some(part) = url.path().strip_prefix("/signed-part/") {
        assert!(
            !request.headers.contains_key("authorization"),
            "the session leaked to the storage service"
        );
        let (id, number) = part.split_once('/').unwrap();
        return keep_part(state, id, number, request);
    }
    if let Some(id) = url.path().strip_prefix("/box/") {
        let link = query["link"].parse().unwrap();
        return super::boxes::bucket(method, id, link, request, state, store);
    }
    if let Some(number) = url.path().strip_prefix("/signed/") {
        // A signed link carries its own permission and must not see the session.
        assert!(
            !request.headers.contains_key("authorization"),
            "the session leaked to the storage service"
        );
        return pack(state, number, request);
    }
    let token = request
        .headers
        .get("authorization")
        .and_then(|a| a.strip_prefix("Bearer "))
        .unwrap_or_default()
        .to_owned();
    if !state.access.contains(&token) {
        return Reply::problem(401, "signed_out", "Sign in to Eng Academi again.");
    }
    assert!(request
        .headers
        .get("x-trunk-client")
        .is_some_and(|c| c.starts_with("trunk-cli/") || c.starts_with("trunk-desktop/")));
    if url.path() == "/auth/me" {
        return Reply::json(
            200,
            json!({ "user_id": 17, "user_name": "reviewer", "is_active": true }),
        );
    }
    if url.path() == "/community/projects/mine" {
        let wanted = query.get("q").map(|q| q.to_lowercase()).unwrap_or_default();
        let found = "motor driver".contains(&wanted);
        let motor = json!({ "title": "Motor driver", "slug": "motor", "role": "editor" });
        let items = if found { vec![motor] } else { Vec::new() };
        return Reply::json(200, json!({ "items": items, "next_cursor": null }));
    }
    let Some(rest) = url
        .path()
        .strip_prefix("/community/projects/motor/trunk/")
        .filter(|_| !state.not_found)
    else {
        return Reply::problem(404, "not_found", "Project not found.");
    };
    match (method, rest.split('/').collect::<Vec<_>>().as_slice()) {
        ("GET", ["sync"]) => {
            let (tag, last) = (
                format!("\"{}.{}\"", state.version, state.types_version),
                state.packs.len() as u64,
            );
            let cursor: u64 = query["cursor"].parse().unwrap();
            let chosen_again = query["types"].parse() != Ok(state.types_version);
            if request.headers.get("if-none-match") == Some(&tag) && cursor == last && !chosen_again
            {
                return Reply(304, vec![("ETag", tag)], Vec::new());
            }
            let packs: Vec<Value> = (cursor + 1..=last)
                .map(|seq| {
                    let pack = &state.packs[seq as usize - 1];
                    let mut sum = hex(&Sha256::digest(pack));
                    if state.damage {
                        sum = "0".repeat(64);
                    }
                    let mut offer = json!({ "seq": seq, "size": pack.len(), "objects": 1, "sha256": sum, "thin": true });
                    if pack.len() <= state.inline {
                        offer["data"] = STANDARD.encode(pack).into();
                    } else if seq % 2 == 0 {
                        offer["url"] = format!("{base}/signed/{seq}").into();
                    } else {
                        offer["url"] = format!("/community/projects/motor/trunk/packs/{seq}").into();
                    }
                    offer
                })
                .collect();
            let mut answer = json!({ "version": state.version, "cursor": last, "default_branch": "main", "role": "editor", "refs": state.refs, "mode": "packs", "packs": packs });
            if state.archived {
                answer["archived"] = true.into();
            }
            if chosen_again {
                answer["file_types"] =
                    json!({ "version": state.types_version, "effective": state.types });
            }
            let mut reply = Reply::json(200, answer);
            reply.1.push(("ETag", tag));
            reply
        }
        ("GET", ["live-url"]) => {
            let number = state.log.len();
            Reply::json(
                200,
                json!({ "url": format!("{base}/live/{number}"), "expires_in": 600 }),
            )
        }
        ("PUT", ["file-types"]) => {
            for (kind, id) in body()["types"].as_object().unwrap() {
                state
                    .types
                    .insert(kind.clone(), id.as_str().unwrap().into());
            }
            state.types_version += 1;
            Reply::json(
                200,
                json!({ "mine": state.types, "everywhere": {}, "effective": state.types, "version": state.types_version, "kinds": [] }),
            )
        }
        ("GET", ["packs", number]) => pack(state, number, request),
        ("POST", ["large", what]) => super::boxes::answer(what, &body(), state, store, base),
        ("POST", ["push"]) => {
            let size = u32::from_be_bytes(request.body[..4].try_into().unwrap()) as usize;
            let asked: Value = serde_json::from_slice(&request.body[4..4 + size]).unwrap();
            let mut data = request.body[4 + size..].to_vec();
            if let Some(id) = asked["upload"].as_str() {
                let Some(upload) = state
                    .uploads
                    .get(id.parse::<usize>().unwrap())
                    .filter(|u| !u.cancelled)
                else {
                    return Reply::problem(
                        404,
                        "not_found",
                        "This upload was cancelled. Push again to start a new one.",
                    );
                };
                let missing = missing(state, upload);
                if !missing.is_empty() {
                    return Reply::json(
                        422,
                        json!({ "detail": { "code": "invalid", "message": "Some parts of this upload have not arrived.", "missing": missing } }),
                    );
                }
                data = upload.parts.values().flatten().copied().collect();
                assert_eq!(
                    (data.len() as u64, hex(&Sha256::digest(&data))),
                    (upload.size, upload.sum.clone())
                );
            }
            push(
                state,
                &asked["updates"],
                asked["cursor"].as_u64().unwrap() as usize,
                data,
                store,
            )
        }
        ("POST", ["uploads"]) => {
            let asked = body();
            let (size, sum) = (
                asked["size"].as_u64().unwrap(),
                asked["sha256"].as_str().unwrap().to_owned(),
            );
            let known = state
                .uploads
                .iter()
                .position(|u| !u.cancelled && (u.size, &u.sum) == (size, &sum));
            let id = known.unwrap_or_else(|| {
                state.uploads.push(Upload {
                    size,
                    sum,
                    parts: BTreeMap::new(),
                    cancelled: false,
                });
                state.uploads.len() - 1
            });
            // Every other part goes straight to the storage service, and the rest to this one.
            let link = |n: &u64| {
                if n.is_multiple_of(2) {
                    format!("{base}/signed-part/{id}/{n}")
                } else {
                    format!("/community/projects/motor/trunk/uploads/{id}/parts/{n}")
                }
            };
            let upload = &state.uploads[id];
            let parts: Vec<Value> = missing(state, upload)
                .iter()
                .map(|n| json!({ "number": n, "url": link(n) }))
                .collect();
            Reply::json(
                200,
                json!({ "id": id.to_string(), "part_size": state.part_size, "received": upload.parts.keys().collect::<Vec<_>>(), "parts": parts, "expires_in": 3600 }),
            )
        }
        ("PUT", ["uploads", id, "parts", number]) => keep_part(state, id, number, request),
        ("DELETE", ["uploads", id]) => {
            state.uploads[id.parse::<usize>().unwrap()].cancelled = true;
            Reply(204, Vec::new(), Vec::new())
        }
        _ => Reply::problem(404, "not_found", "Upload not found."),
    }
}

fn missing(state: &State, upload: &Upload) -> Vec<u64> {
    (1..=upload.size.div_ceil(state.part_size as u64))
        .filter(|n| !upload.parts.contains_key(n))
        .collect()
}

fn keep_part(state: &mut State, id: &str, number: &str, request: &Request) -> Reply {
    let (size, number): (u64, u64) = (state.part_size as u64, number.parse().unwrap());
    let upload = &mut state.uploads[id.parse::<usize>().unwrap()];
    assert_eq!(
        request.body.len() as u64,
        size.min(upload.size - (number - 1) * size),
        "part {number}"
    );
    upload.parts.insert(number, request.body.clone());
    Reply(204, Vec::new(), Vec::new())
}

fn pack(state: &State, number: &str, request: &Request) -> Reply {
    let pack = &state.packs[number.parse::<usize>().unwrap() - 1];
    let from = request
        .headers
        .get("range")
        .and_then(|r| r.strip_prefix("bytes=")?.strip_suffix('-')?.parse().ok())
        .unwrap_or(0);
    Reply(
        if from > 0 { 206 } else { 200 },
        Vec::new(),
        pack[from..].to_vec(),
    )
}

fn push(
    state: &mut State,
    updates: &Value,
    seen: usize,
    data: Vec<u8>,
    store: &std::path::Path,
) -> Reply {
    let updates: Vec<[String; 3]> = updates
        .as_array()
        .unwrap()
        .iter()
        .map(|u| ["ref", "old", "new"].map(|k| u[k].as_str().unwrap().to_owned()))
        .collect();
    if !data.is_empty() {
        let mut child = super::isolated("git")
            .current_dir(store)
            .args(["index-pack", "--stdin", "--fix-thin", "--strict"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&data).ok();
        if !child.wait().unwrap().success() {
            return Reply::problem(
                422,
                "invalid_pack",
                "These files could not be read as Git history.",
            );
        }
    }
    let tips: Vec<&str> = updates
        .iter()
        .map(|u| u[2].as_str())
        .filter(|id| *id != ZERO)
        .collect();
    let missing = super::boxes::missing(state, store, &tips);
    if !missing.is_empty() {
        return Reply::json(
            422,
            json!({ "detail": { "code": "missing_files", "message": "One large file of this push is not in the project yet.", "missing": missing } }),
        );
    }
    let now =
        |state: &State, name: &str| state.refs.get(name).cloned().unwrap_or_else(|| ZERO.into());
    // The client may go on from this number: past its own pack when nothing came in between.
    let done = |state: &State, mine: bool| {
        let refs: BTreeMap<_, _> = updates.iter().map(|[name, _, new]| (name, new)).collect();
        let cursor = if seen + usize::from(mine) == state.packs.len() {
            state.packs.len()
        } else {
            seen
        };
        json!({ "version": state.version, "cursor": cursor, "refs": refs, "commits": 1, "web_url": "https://www.engacademi.org/community/projects/motor" })
    };
    if updates
        .iter()
        .all(|[name, _, new]| now(state, name) == *new)
    {
        let mine = !data.is_empty() && state.packs.last() == Some(&data);
        return Reply::json(200, done(state, mine));
    }
    if updates
        .iter()
        .any(|[name, old, _]| now(state, name) != *old)
    {
        return Reply::json(
            409,
            json!({ "detail": { "code": "stale_ref", "message": "Someone pushed first.", "refs": state.refs } }),
        );
    }
    let mine = !data.is_empty();
    if mine {
        state.packs.push(data);
    }
    for [name, _, new] in &updates {
        let mut git: Command = super::isolated("git");
        git.current_dir(store).arg("update-ref");
        if new == ZERO {
            state.refs.remove(name);
            git.args(["-d", name]);
        } else {
            state.refs.insert(name.clone(), new.clone());
            git.args([name, new]);
        }
        assert!(git.status().unwrap().success());
    }
    state.version += 1;
    Reply::json(200, done(state, mine))
}

fn sign_in(step: &str, body: &Value, state: &mut State) -> Reply {
    let grant = |state: &mut State, n: usize| {
        state.access = vec![format!("access-{n}"), super::TOKEN.into()];
        state.refresh.entry(format!("refresh-{n}")).or_insert(None);
        Reply::json(
            200,
            json!({ "access_token": format!("access-{n}"), "token_type": "bearer", "expires_in": 3600, "refresh_token": format!("refresh-{n}"), "device_id": "d1", "username": "reviewer" }),
        )
    };
    if matches!(step, "start" | "password") {
        let version = env!("CARGO_PKG_VERSION");
        let ours = |client: &str| {
            ["trunk-cli", "trunk-desktop"]
                .iter()
                .any(|name| client == format!("{name}/{version}"))
        };
        assert!(body["client"].as_str().is_some_and(ours), "{body}");
        assert!(
            body["platform"].as_str().is_some_and(|p| p.contains("; ")),
            "{body}"
        );
    }
    let next = state.refresh.len() + 1;
    match step {
        "start" => Reply::json(
            200,
            json!({ "device_code": "device-secret", "user_code": "WDJB-MJHT", "verification_url": "https://www.engacademi.org/device", "verification_url_complete": "https://www.engacademi.org/device?code=WDJB-MJHT", "expires_in": 600, "interval": 1 }),
        ),
        "token" if body["device_code"] == "device-secret" => {
            if std::mem::replace(&mut state.approved, true) {
                grant(state, next)
            } else {
                Reply::problem(428, "authorization_pending", "Waiting for approval.")
            }
        }
        "password" if body["username"] == "reviewer" && body["password"] == "test & = ✓" => {
            grant(state, next)
        }
        "password" => Reply::problem(401, "signed_out", "Incorrect username or password."),
        "refresh" => match state
            .refresh
            .get(body["refresh_token"].as_str().unwrap())
            .copied()
        {
            Some(None) => {
                state
                    .refresh
                    .insert(body["refresh_token"].as_str().unwrap().into(), Some(next));
                grant(state, next)
            }
            Some(Some(same)) if !state.later => grant(state, same),
            _ => {
                state.refresh.clear();
                Reply::problem(
                    401,
                    "device_revoked",
                    "This device was signed out. Sign in again.",
                )
            }
        },
        "logout" => {
            state.refresh.clear();
            Reply(204, Vec::new(), Vec::new())
        }
        _ => Reply::problem(404, "not_found", "Unknown."),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
