//! Following a project: what anybody pushes is heard at once, for as long as somebody looks. One thread listens to the
//! service's live stream, and connects again when a connection ends.
use crate::{
    api::{random, Api},
    error::{Error, Kind, Result},
    project::Project,
    session::Session,
    sync::linked,
    task::{Cancel, Task},
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read},
    sync::{
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use url::Url;

/// A connection that is back sooner is not worth a word.
const LOST: Duration = Duration::from_secs(6);
const MOST_WAIT: Duration = Duration::from_secs(120);
/// A link that ends this soon is not used any more.
const SPARE: Duration = Duration::from_secs(30);
/// A longer line does not come from the service.
const LINE: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The project's version, at the start of every connection and after everything that changes the project.
    Version(u64),
    /// Nobody has answered for some seconds. The follower goes on trying, with longer and longer pauses.
    Lost,
    /// This account cannot follow the project, or not any more.
    Ended,
}

/// A pause that grows with every attempt in vain, and that no two people share.
pub fn pause(attempts: u32, most: Duration) -> Duration {
    most.min(Duration::from_secs(1 << attempts.min(10)))
        .mul_f64(0.5 + random())
}

/// Listens until it is dropped. That closes the connection and ends the thread at once.
pub struct Follower {
    cancel: Cancel,
    heard: Receiver<Heard>,
    hurry: Sender<()>,
}

impl Follower {
    /// What was heard since the last call, the oldest first.
    pub fn heard(&self) -> Option<Heard> {
        self.heard.try_recv().ok()
    }
    /// Do not wait with the next attempt. For somebody who has just come back to the network or to the window.
    pub fn hurry(&self) {
        self.hurry.send(()).ok();
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Follow the project that this copy is connected to. `wake` is called, from another thread, whenever there is something
/// to hear.
pub fn follow(
    project: &Project,
    session: Arc<Session>,
    wake: impl Fn() + Send + 'static,
) -> Result<Follower> {
    let url = linked(project, &session)?;
    let task = Task::quiet();
    let (say, heard) = channel();
    let (hurry, hurried) = channel();
    let cancel = task.cancel_handle();
    let listener = Listener {
        agent: task.connect(&url),
        session,
        url,
        task,
        hurried,
        link: None,
        say: Box::new(move |words| {
            say.send(words).ok();
            wake();
        }),
    };
    thread::Builder::new()
        .name("trunk-live".into())
        .spawn(move || listener.run())?;
    Ok(Follower {
        cancel,
        heard,
        hurry,
    })
}

struct Listener {
    session: Arc<Session>,
    url: Url,
    task: Task,
    /// Connections for the stream alone, because it holds one for minutes.
    agent: ureq::Agent,
    hurried: Receiver<()>,
    /// The address of the stream, and until when it is good.
    link: Option<(Url, Instant)>,
    say: Box<dyn Fn(Heard) + Send>,
}

/// Why a connection is over.
#[derive(Debug, PartialEq)]
enum End {
    /// Its time was up.
    Renew,
    Access,
    Broken,
}

#[derive(Deserialize)]
struct Offer {
    url: String,
    expires_in: u64,
}

impl Listener {
    fn run(mut self) {
        let (mut failures, mut silent, mut told) = (0, Instant::now(), false);
        loop {
            let mut greeted = false;
            let end = self.listen(&mut greeted);
            if self.task.is_cancelled() {
                return;
            }
            if greeted {
                (failures, silent, told) = (0, Instant::now(), false);
            }
            match end {
                Ok(End::Renew) => continue,
                Ok(End::Access) => return (self.say)(Heard::Ended),
                Err(e) if matches!(e.kind(), Kind::SignIn | Kind::Forbidden | Kind::NotFound) => {
                    return (self.say)(Heard::Ended)
                }
                Ok(End::Broken) | Err(_) => {}
            }
            let until = Instant::now() + pause(failures, MOST_WAIT);
            failures += 1;
            loop {
                let word = (!told).then(|| silent + LOST);
                let next = word.map_or(until, |word| word.min(until));
                let pause = next.saturating_duration_since(Instant::now());
                match self.hurried.recv_timeout(pause) {
                    Ok(()) => failures = 0,
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) if next < until => {
                        told = true;
                        (self.say)(Heard::Lost);
                        continue;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                }
                break;
            }
        }
    }

    /// Hold one connection until it ends. `greeted` tells that the service answered.
    fn listen(&mut self, greeted: &mut bool) -> Result<End> {
        let address = self.address()?;
        let request = self
            .agent
            .get(address.as_str())
            .header("Accept", "text/event-stream");
        let answer = request.call().map_err(|e| Error::from(e.to_string()))?;
        if answer.status() != 200 {
            // The link may have lost its power early. Asking for another one tells whether access ended.
            self.link = None;
            return Ok(End::Broken);
        }
        let end = events(
            BufReader::new(answer.into_body().into_reader()),
            |name, data| {
                match (name, data["version"].as_u64()) {
                    ("hello" | "change", Some(version)) => {
                        *greeted = true;
                        (self.say)(Heard::Version(version));
                    }
                    ("end", _) => {
                        return Some(match data["reason"].as_str() {
                            Some("renew") => End::Renew,
                            Some("access") => End::Access,
                            _ => End::Broken,
                        })
                    }
                    _ => {}
                }
                None
            },
        );
        if let Some(end) = end {
            self.link = None;
            return Ok(end);
        }
        Ok(End::Broken)
    }

    fn address(&mut self) -> Result<Url> {
        if let Some((url, until)) = &self.link {
            if Instant::now() < *until {
                return Ok(url.clone());
            }
        }
        let api = Api::new(&self.session, &self.task).impatient();
        let ask = self.url.join("trunk/live-url").map_err(|e| e.to_string())?;
        let answer = api.get(&ask, &[])?;
        if answer.status != 200 {
            return Err(answer.error());
        }
        let offer: Offer = answer.json()?;
        let (address, _) = api.address(&offer.url)?;
        let until = Instant::now()
            + Duration::from_secs(offer.expires_in.min(86_400)).saturating_sub(SPARE);
        self.link = Some((address.clone(), until));
        Ok(address)
    }
}

/// Read server-sent events until `hear` gives an end, or nothing more comes. Comments, ids and other fields say nothing here.
fn events<E>(mut from: impl BufRead, mut hear: impl FnMut(&str, &Value) -> Option<E>) -> Option<E> {
    let (mut name, mut data) = (String::new(), String::new());
    loop {
        let mut line = Vec::new();
        let read = from.by_ref().take(LINE).read_until(b'\n', &mut line).ok()?;
        if read == 0 || !line.ends_with(b"\n") {
            return None;
        }
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end_matches(['\n', '\r']);
        if line.is_empty() {
            let end = serde_json::from_str(&data)
                .ok()
                .and_then(|data| hear(&name, &data));
            if end.is_some() {
                return end;
            }
            (name, data) = (String::new(), String::new());
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => name = value.to_owned(),
            "data" => data.push_str(value),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_read_as_browsers_read_them() {
        let read = |text: &str| {
            let mut seen = Vec::new();
            let end = events(text.as_bytes(), |name, data| {
                seen.push((name.to_owned(), data["version"].as_u64()));
                (name == "end").then_some(())
            });
            (seen, end.is_some())
        };
        let hello = ("hello".to_owned(), Some(7));
        assert_eq!(
            read("retry: 2000\nevent: hello\nid: 7\ndata: {\"version\":7}\n\n: still here\n\nevent: end\ndata: {}\n\nevent: late\ndata: {}\n\n"),
            (vec![hello.clone(), ("end".into(), None)], true)
        );
        assert_eq!(
            read("event:hello\r\ndata:{\"version\":\r\ndata:7}\r\n\r\n"),
            (vec![hello], false)
        );
        // Half an event at the end, and data that is no JSON, say nothing.
        assert_eq!(
            read("event: hello\ndata: {\"version\":7}\n"),
            (vec![], false)
        );
        assert_eq!(read("event: hello\ndata: oops\n\n"), (vec![], false));
    }
}
