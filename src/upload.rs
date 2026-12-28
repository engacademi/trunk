//! Pushes that are too large for one request. The pack goes up in parts, several at a time. A part that has arrived is
//! never sent again, not after a lost connection and not after this computer was restarted: the pack stays in
//! `.git/trunk`, and the service knows it by its checksum.
use crate::{
    api::{Answer, Api, Counted, Payload, Wait},
    error::{Error, Kind, Result},
    pack::Pack,
    project::Project,
    sync::{request, Update},
    task::Stage,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Mutex,
    },
    time::Duration,
};
use ureq::http::Method;
use url::Url;

/// Connections for one upload.
const AT_ONCE: usize = 4;
/// Links to the storage service end after an hour, and an upload after two days.
const ROUNDS: usize = 50;

#[derive(Deserialize)]
struct Upload {
    id: String,
    part_size: u64,
    /// The parts that are still missing.
    parts: Vec<Part>,
}

#[derive(Deserialize)]
struct Part {
    number: u64,
    /// A link to the storage service, or a path on this API that needs the session.
    url: String,
}

/// Send the pack, then the push that names it. The answer is the one to the push.
pub(crate) fn push(
    project: &Project,
    url: &Url,
    api: &Api,
    updates: &[Update],
    cursor: u64,
    pack: &Pack,
    path: &Path,
) -> Result<Answer> {
    let mut idle = 0;
    for _ in 0..ROUNDS {
        // The service knows an upload that it already has by its size and checksum, and lists what is missing.
        let about = json!({ "size": pack.size, "sha256": pack.sha256 });
        let answer = api.send(
            Method::POST,
            &join(url, "trunk/uploads")?,
            &[],
            Payload::Json(&about),
        )?;
        if answer.status != 200 {
            return Ok(answer);
        }
        let upload: Upload = answer.json()?;
        let (arrived, all) = send(api, pack, path, &upload)?;
        if !all {
            // Links ended before everything was sent. New ones that nothing gets through will not get better.
            idle = if arrived { 0 } else { idle + 1 };
            if idle > 2 {
                break;
            }
            continue;
        }
        let answer = request(
            url,
            api,
            updates,
            cursor,
            Some(&pack.sha256),
            Some(&upload.id),
            &[],
        )?;
        match (answer.status, answer.code().as_deref()) {
            // The upload ended, or a part did not reach the storage.
            (404, Some("not_found")) => continue,
            (422, Some("invalid")) if answer.names("missing") => continue,
            // This push cannot succeed as it is. The next one needs other files.
            (409, _) | (422, _) => {
                api.send(
                    Method::DELETE,
                    &join(url, &format!("trunk/uploads/{}", upload.id))?,
                    &[],
                    Payload::Empty,
                )
                .ok();
                project.forget_pack()?;
            }
            (200, _) => project.forget_pack()?,
            _ => {}
        }
        return Ok(answer);
    }
    Err("The upload did not come to an end. Run trunk push again, and it goes on from where it stopped.".into())
}

fn join(url: &Url, path: &str) -> Result<Url> {
    url.join(path)
        .map_err(|_| "Eng Academi's address is not valid.".into())
}

/// Send what is missing. Tells whether any part arrived, and whether all did. If not, the links ended first.
fn send(api: &Api, pack: &Pack, path: &Path, upload: &Upload) -> Result<(bool, bool)> {
    let count = pack.size.div_ceil(upload.part_size.max(1));
    if upload.part_size == 0
        || upload
            .parts
            .iter()
            .any(|part| part.number == 0 || part.number > count)
    {
        return Err(
            "Eng Academi's answer about this upload could not be read. Update Trunk and try again."
                .into(),
        );
    }
    let span = |part: &Part| {
        let from = (part.number - 1) * upload.part_size;
        (from, upload.part_size.min(pack.size - from))
    };
    let arrived =
        AtomicU64::new(pack.size - upload.parts.iter().map(|part| span(part).1).sum::<u64>());
    let (next, accepted, ended) = (
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        Mutex::new(Ok(true)),
    );
    let work = || {
        while let Some(part) = upload.parts.get(next.fetch_add(1, Ordering::Relaxed)) {
            let (from, size) = span(part);
            let done = send_part(api, path, &part.url, from, size, &arrived, pack.size);
            if matches!(done, Ok(true)) {
                accepted.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            next.store(upload.parts.len(), Ordering::Relaxed);
            let mut ended = ended.lock().unwrap();
            if ended.is_ok() {
                *ended = done;
            }
            return;
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..upload.parts.len().min(AT_ONCE) {
            scope.spawn(work);
        }
        work();
    });
    let all = ended.into_inner().unwrap()?;
    Ok((accepted.into_inner() > 0, all))
}

fn send_part(
    api: &Api,
    path: &Path,
    link: &str,
    from: u64,
    size: u64,
    arrived: &AtomicU64,
    total: u64,
) -> Result<bool> {
    let (address, ours) = api.address(link)?;
    let mut wait = Wait::new(Duration::from_secs(120));
    let mut renewed = false;
    loop {
        api.task.check()?;
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(from))?;
        let sent = AtomicU64::new(0);
        let report = |bytes: u64| {
            sent.fetch_add(bytes, Ordering::Relaxed);
            api.task.step(
                Stage::Sending,
                arrived.fetch_add(bytes, Ordering::Relaxed) + bytes,
                total,
            );
        };
        let mut body = Counted {
            inner: file.take(size),
            task: api.task,
            report: &report,
        };
        let token = if ours {
            Some(api.session.token(api.task, Duration::from_secs(10))?)
        } else {
            None
        };
        let (reason, at_least) = match api.put(
            &address,
            token.as_ref().map(|t| t.as_str()),
            &mut body,
            size,
        ) {
            Ok(answer) => match answer.status {
                200..=299 => return Ok(true),
                401 if !renewed
                    && token.as_ref().is_some_and(|t| {
                        api.session
                            .renew_after_refusal(t, api.task)
                            .unwrap_or(false)
                    }) =>
                {
                    renewed = true;
                    arrived.fetch_sub(sent.into_inner(), Ordering::Relaxed);
                    continue;
                }
                403 | 404 | 410 if !ours => return Ok(false),
                429 | 500 | 502..=504 => (answer.error(), answer.retry_after),
                _ if ours => return Err(answer.error()),
                status => {
                    return Err(format!(
                    "A part of this push was not accepted by the storage service (HTTP {status})."
                )
                    .into())
                }
            },
            Err(e) => {
                api.unreachable(e)?;
                (Error::new(Kind::Offline, "The connection was lost during the upload. Run trunk push again, and it goes on from where it stopped."), None)
            }
        };
        arrived.fetch_sub(sent.into_inner(), Ordering::Relaxed);
        wait.pause(api.task, reason, at_least)?;
    }
}
