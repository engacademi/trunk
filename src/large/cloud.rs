//! Large files between this computer and the storage of the project. The service signs links and records what arrived.
//! The contents never pass through it.
use super::{
    gather::{Job, Trouble},
    lanes::Lanes,
    *,
};
use crate::api::{client_name, Answer, Api, Counted, Payload, Wait};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::Read,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Mutex, OnceLock,
    },
    time::Instant,
};
use trunk_large::{
    boxes::check_head,
    fill::{fill, Known, Place},
    join::Part,
    times::timed,
    BOX,
};
use ureq::{
    http::{Method, Request, Response},
    Agent, Body, SendBody,
};
use url::Url;

/// Files and boxes in one request to the service.
const FILES: usize = 2000;
const BOXES: usize = 1000;
const LINKS: usize = 500;
/// Boxes of files that are finished in one request.
const FINISHED: usize = 8000;
/// Links end after an hour. Whoever starts something with an older one than this gets a new one first.
const FRESH: Duration = Duration::from_secs(45 * 60);
/// How long a transfer that does not move is tried again.
const PATIENCE: Duration = Duration::from_secs(120);
/// Bytes that nobody needs between two pieces cost less time than another request.
const GAP: u32 = 256 * 1024;
/// The most and the least that one request brings.
const RUN: std::ops::RangeInclusive<u64> = 4 * 1024 * 1024..=BOX as u64;
/// Times that an upload starts again when something of it did not arrive.
const ROUNDS: usize = 50;

pub(crate) struct Cloud<'a> {
    api: &'a Api<'a>,
    url: &'a Url,
    links: Mutex<Links>,
    /// Of this transfer alone. Stopping a task closes the connections that it shares with others, and those would have to
    /// send whole boxes again.
    connections: OnceLock<Agent>,
}

#[derive(Default)]
struct Links {
    /// The files that somebody will ask for, in this order, and what they are called here.
    wanted: Vec<Id>,
    names: HashMap<Id, String>,
    plans: HashMap<Id, Place>,
    /// For each file, when its boxes got their links.
    since: HashMap<Id, Instant>,
    boxes: HashMap<Id, String>,
}

#[derive(Deserialize)]
struct Given {
    files: HashMap<Id, GivenFile>,
    boxes: HashMap<Id, String>,
}

#[derive(Deserialize)]
struct GivenFile {
    plan: PlanPlace,
}

#[derive(Serialize, Deserialize)]
struct PlanPlace {
    #[serde(rename = "box")]
    in_box: Id,
    offset: u32,
    length: u32,
}

#[derive(Deserialize)]
struct Started {
    have: Vec<Id>,
    boxes: Vec<Awaited>,
}

/// A box that the project does not have yet, and where it wants it.
#[derive(Deserialize)]
struct Awaited {
    id: Id,
    url: String,
    #[serde(default)]
    headers: HashMap<String, String>,
}

/// How it went with a box.
enum Put {
    Arrived,
    /// Its link ended first, or it is not what it was.
    Ended,
    /// There were more connections than is good for the line.
    GivenUp,
}

/// Several pieces of one box that one request brings.
struct Run {
    in_box: Id,
    jobs: Vec<Job>,
}

impl Run {
    fn end(&self) -> u32 {
        self.jobs.last().map_or(0, |job| job.offset + job.stored)
    }
}

impl<'a> Cloud<'a> {
    pub fn new(api: &'a Api<'a>, url: &'a Url) -> Self {
        Self {
            api,
            url,
            links: Mutex::default(),
            connections: OnceLock::new(),
        }
    }

    fn connection(&self) -> &Agent {
        let connect = || self.api.task.connect(self.api.session.base());
        self.connections.get_or_init(connect)
    }

    fn ask(&self, what: &str, body: &Value) -> Result<Answer> {
        let address = self
            .url
            .join(&format!("trunk/large/{what}"))
            .map_err(|_| "Eng Academi's address is not valid.")?;
        let json = Payload::Json(body);
        let answer = timed("requests to the service", || {
            self.api.send(Method::POST, &address, &[], json)
        })?;
        if answer.status == 404 && answer.code().is_none() {
            return Err(format!("Eng Academi does not take files of {} or more from Trunk yet. Your work is saved on this computer. Try again later.", size(LARGE)).into());
        }
        Ok(answer)
    }

    // Bringing

    /// Say which files will be asked for, so that one request gets links for many of them.
    pub fn expect(&self, files: &[(PathBuf, Card)]) {
        let mut links = self.links.lock().unwrap();
        for (path, card) in files {
            links.wanted.push(card.id);
            links.names.insert(card.id, plain(&path.to_string_lossy()));
        }
    }

    fn is_missing(&self, id: Id) -> Error {
        let links = self.links.lock().unwrap();
        let name = links.names.get(&id).map_or("a large file", String::as_str);
        Error::new(Kind::NotFound, format!("The project does not have the contents of {name}. Whoever has the file can push it again.")).with_code("missing_files")
    }

    /// Get links for these files unless there are fresh ones. Files that the project does not have get none.
    fn look_up(&self, ids: &[Id]) -> Result<()> {
        for id in ids {
            let some: Vec<Id> = {
                let links = self.links.lock().unwrap();
                if links
                    .since
                    .get(id)
                    .is_some_and(|since| since.elapsed() < FRESH)
                {
                    continue;
                }
                let next = links
                    .wanted
                    .iter()
                    .skip_while(|wanted| *wanted != id)
                    .skip(1);
                let next = next.filter(|id| !links.since.contains_key(id));
                std::iter::once(id)
                    .chain(next)
                    .take(LINKS)
                    .copied()
                    .collect()
            };
            self.get_links(&some)?;
        }
        Ok(())
    }

    fn get_links(&self, ids: &[Id]) -> Result<()> {
        let answer = self.ask("links", &json!({ "files": ids }))?;
        if answer.status == 413 && ids.len() > 1 {
            // Files of many boxes: ask for fewer at a time.
            return self.get_links(&ids[..ids.len() / 2]);
        }
        if answer.status != 200 {
            return Err(answer.error());
        }
        let given: Given = answer.json()?;
        let mut links = self.links.lock().unwrap();
        for id in ids {
            links.since.insert(*id, Instant::now());
        }
        for (id, file) in given.files {
            let place = Place {
                in_box: file.plan.in_box,
                offset: file.plan.offset,
                stored: file.plan.length,
            };
            links.plans.insert(id, place);
        }
        links.boxes.extend(given.boxes);
        Ok(())
    }

    /// Which of these files the project has.
    pub fn has(&self, cards: &[Card]) -> Result<HashSet<Id>> {
        let ids: Vec<Id> = cards.iter().map(|card| card.id).collect();
        self.look_up(&ids)?;
        let links = self.links.lock().unwrap();
        Ok(ids
            .into_iter()
            .filter(|id| links.plans.contains_key(id))
            .collect())
    }

    /// Get the plans of these files, and keep them on this computer.
    pub fn plans(&self, store: &Store, cards: &[Card]) -> Result<Vec<Plan>> {
        let ids: Vec<Id> = cards.iter().map(|card| card.id).collect();
        self.look_up(&ids)?;
        let mut plans = Vec::with_capacity(cards.len());
        // The plans of a commit are side by side in one box, so one request brings many.
        let mut places: Vec<(Place, Card)> = Vec::new();
        for card in cards {
            let place = self.links.lock().unwrap().plans.get(&card.id).copied();
            let place = place.ok_or_else(|| self.is_missing(card.id))?;
            if place.stored as usize > trunk_large::PIECE
                || place.offset as usize + place.stored as usize > BOX
            {
                return Err(problem(trunk_large::Error::Damaged, None));
            }
            places.push((place, *card));
        }
        places.sort_by_key(|(place, _)| (place.in_box, place.offset));
        let mut rest = places.as_slice();
        while let Some((first, _)) = rest.first() {
            let mut end = first.offset;
            let near = |(place, _): &&(Place, Card)| {
                let near = place.in_box == first.in_box
                    && place.offset <= end.saturating_add(GAP)
                    && place.offset - first.offset < *RUN.start() as u32;
                end = end.max(place.offset + place.stored);
                near
            };
            let (some, after) = rest.split_at(rest.iter().take_while(near).count());
            rest = after;
            let last = some
                .iter()
                .map(|(place, _)| place.offset + place.stored)
                .max()
                .expect("has one");
            let bytes = self.read(some[0].1.id, first.in_box, first.offset, last)?;
            for (place, card) in some {
                let stored =
                    &bytes[(place.offset - first.offset) as usize..][..place.stored as usize];
                let plan = Plan::unpack(stored).and_then(|plan| match plan.card == *card {
                    true => Ok(plan),
                    false => Err(trunk_large::Error::Damaged),
                });
                let plan =
                    plan.map_err(|e| problem(self.really(e, card.id, place.in_box), None))?;
                store.keep_plan(&plan, *place)?;
                plans.push(plan);
            }
        }
        Ok(plans)
    }

    /// Contents that cannot be read may be encrypted. The first bytes of their box tell.
    fn really(&self, error: trunk_large::Error, file: Id, in_box: Id) -> trunk_large::Error {
        if !matches!(error, trunk_large::Error::Damaged) {
            return error;
        }
        let head = self.read(file, in_box, 0, 28).unwrap_or_default();
        check_head(&head).err().unwrap_or(error)
    }

    /// The bytes of a box from one place to another, in memory.
    fn read(&self, file: Id, in_box: Id, from: u32, to: u32) -> Result<Vec<u8>> {
        let mut bytes = vec![0; (to - from) as usize];
        let mut have = 0;
        self.stream(file, in_box, from, to, &mut |body, at| {
            have = (at - from) as usize;
            while have < bytes.len() {
                match body.read(&mut bytes[have..]) {
                    Ok(0) | Err(_) => return Ok(from + have as u32),
                    Ok(some) => have += some,
                }
            }
            Ok(to)
        })?;
        Ok(bytes)
    }

    /// Ask for a part of a box until all of it has arrived. `take` reads from the answer, which begins at the given place, and
    /// returns how far it came. Whatever it has is not asked for again.
    fn stream(
        &self,
        file: Id,
        in_box: Id,
        from: u32,
        to: u32,
        take: &mut dyn FnMut(&mut dyn Read, u32) -> Result<u32>,
    ) -> Result<()> {
        let (mut at, mut wait, mut renewed) = (from, Wait::new(PATIENCE), 0);
        while at < to {
            self.api.task.check()?;
            self.look_up(&[file])?;
            let link = self.links.lock().unwrap().boxes.get(&in_box).cloned();
            let link = link.ok_or_else(|| self.is_missing(file))?;
            let answer = timed("wait for the storage", || self.get(&link, at, to))?;
            let reason = match answer {
                Ok(mut answer) => match answer.status().as_u16() {
                    status @ (200 | 206) => {
                        let mut body = answer.body_mut().as_reader();
                        if status == 200 && at > 0 {
                            // This server sends everything from the start.
                            std::io::copy(&mut body.by_ref().take(at.into()), &mut std::io::sink())
                                .ok();
                        }
                        let before = at;
                        at = take(&mut body.take((to - at).into()), at)?;
                        if at > before {
                            (wait, renewed) = (Wait::new(PATIENCE), 0); // it moves, so patience starts again
                        }
                        Error::new(Kind::Offline, "The connection was lost during the download. Run the command again, and it goes on from where it stopped.")
                    }
                    403 | 404 | 410 if renewed < 3 => {
                        renewed += 1;
                        let mut links = self.links.lock().unwrap();
                        if links.boxes.get(&in_box) == Some(&link) {
                            links.since.remove(&file); // nobody else got a new link in the meantime
                        }
                        continue;
                    }
                    429 | 500 | 502..=504 => Error::new(
                        Kind::Busy,
                        "The storage of the project is busy for a moment.",
                    ),
                    status => {
                        return Err(format!(
                            "A large file could not be downloaded (HTTP {status}). Try again."
                        )
                        .into())
                    }
                },
                Err(reason) => reason,
            };
            if at < to {
                wait.pause(self.api.task, reason, None)?;
            }
        }
        Ok(())
    }

    /// The outer error cannot get better, the inner one can.
    fn get(&self, link: &str, from: u32, to: u32) -> Result<Result<Response<Body>, Error>> {
        let (address, ours) = self.api.address(link)?;
        let mut request = self
            .connection()
            .get(address.as_str())
            .header("Range", format!("bytes={from}-{}", to - 1));
        if ours {
            let token = self.api.session.token(self.api.task, PATIENCE)?;
            request = request
                .header("Authorization", format!("Bearer {}", token.as_str()))
                .header("X-Trunk-Client", client_name());
        }
        match request.call() {
            Ok(answer) => Ok(Ok(answer)),
            Err(e) => Ok(Err(self.api.unreachable(e)?)),
        }
    }

    /// Bring these pieces into the files that wait for them, over several connections. `done` bytes of `total` were there
    /// before.
    pub(super) fn fetch(
        &self,
        jobs: &[Job],
        parts: &[Part],
        (done, total): (u64, u64),
        trouble: &Trouble,
    ) -> Result<()> {
        let runs = into_runs(jobs, jobs.iter().map(|job| u64::from(job.stored)).sum());
        let (next, received) = (AtomicUsize::new(0), AtomicU64::new(0));
        self.api.task.step(Stage::Receiving, done, total);
        let lanes = Lanes::new(runs.len(), 0, &received);
        lanes.run(&|lane| {
            let mut press = Press::new()?;
            while let Some(run) = runs.get(next.fetch_add(1, Ordering::Relaxed)) {
                if trouble.any.load(Ordering::Relaxed) {
                    return Ok(false);
                }
                self.download(run, parts, &mut press, &|bytes| {
                    let now = done + received.fetch_add(bytes, Ordering::Relaxed) + bytes;
                    self.api.task.step(Stage::Receiving, now.min(total), total);
                })?;
                if !lanes.goes_on(lane) {
                    return Ok(true);
                }
            }
            Ok(false)
        })
    }

    fn download(
        &self,
        run: &Run,
        parts: &[Part],
        press: &mut Press,
        report: &dyn Fn(u64),
    ) -> Result<()> {
        let file = parts[run.jobs[0].part].plan().card.id;
        let (mut done, mut broken) = (0, 0);
        while done < run.jobs.len() {
            let from = run.jobs[done].offset;
            let mut damage = None;
            self.stream(file, run.in_box, from, run.end(), &mut |body, mut at| {
                let mut stored = Vec::new();
                while let Some(job) = run.jobs.get(done).filter(|_| damage.is_none()) {
                    stored.resize((job.offset + job.stored - at) as usize, 0);
                    if timed("receive", || body.read_exact(&mut stored)).is_err() {
                        break;
                    }
                    self.api.task.check()?;
                    let piece = &stored[(job.offset - at) as usize..];
                    match parts[job.part].put(job.piece, piece, press) {
                        Ok(()) => (broken, done) = (0, done + 1),
                        Err(e @ trunk_large::Error::Damaged) => damage = Some(e),
                        Err(e) => return Err(problem(e, None)),
                    }
                    if damage.is_none() {
                        report(job.stored.into());
                        at = job.offset + job.stored;
                    }
                }
                Ok(match damage {
                    Some(_) => run.end(), // leave this answer, and ask again from the piece that was broken
                    None => run.jobs.get(done).map_or(run.end(), |job| job.offset),
                })
            })?;
            if let Some(damage) = damage {
                broken += 1;
                if broken > 2 {
                    return Err(problem(self.really(damage, file, run.in_box), None));
                }
            }
        }
        Ok(())
    }

    // Sending

    /// Those of these files that the project does not have.
    pub fn lost(&self, cards: &[Card]) -> Result<Vec<Card>> {
        let mut lost = Vec::new();
        for some in cards.chunks(FILES) {
            let have = self.start(some, &[])?.have;
            lost.extend(some.iter().filter(|card| !have.contains(&card.id)));
        }
        Ok(lost)
    }

    /// Bring the contents of these files to the project. Returns how many bytes went over, and the boxes that the project
    /// has now.
    pub fn send(&self, project: &Project, cards: &[Card]) -> Result<(u64, Vec<Id>)> {
        let (mut bytes, mut boxes) = (0, Vec::new());
        for some in cards.chunks(FILES) {
            let mut left = some.to_vec();
            let mut idle = 0;
            for _ in 0..ROUNDS {
                let (sent, arrived, still) = self.send_once(project, &left)?;
                bytes += sent;
                boxes.extend(arrived);
                idle = if sent > 0 || still.len() < left.len() {
                    0
                } else {
                    idle + 1
                };
                left = still;
                if left.is_empty() || idle > 2 {
                    break;
                }
            }
            if !left.is_empty() {
                return Err("The upload did not come to an end. Run trunk push again, and it goes on from where it stopped.".into());
            }
        }
        Ok((bytes, boxes))
    }

    fn start(&self, files: &[Card], boxes: &[(Id, u64)]) -> Result<Started> {
        let boxes: Vec<Value> = boxes
            .iter()
            .map(|(id, size)| json!({ "id": id, "size": size }))
            .collect();
        let answer = self.ask("start", &json!({ "files": files, "boxes": boxes }))?;
        match answer.status {
            200 => answer.json(),
            _ => Err(answer.error()),
        }
    }

    /// Returns what was sent, the boxes that arrived, and the files that need another try.
    fn send_once(&self, project: &Project, cards: &[Card]) -> Result<(u64, Vec<Id>, Vec<Card>)> {
        let store = project.store();
        let mut plans: Vec<(Plan, Place)> = Vec::new();
        let (mut have, mut unknown) = (HashSet::new(), Vec::new());
        for card in cards {
            match store.plan(*card) {
                Some(found) => plans.push(found),
                None => unknown.push(*card),
            }
        }
        if !unknown.is_empty() {
            // The project may have files of which this computer only knows the cards.
            have.extend(self.start(&unknown, &[])?.have);
            for card in unknown.iter().filter(|card| !have.contains(&card.id)) {
                plans.push(project.fill_again(*card)?);
            }
        }
        // Only the boxes that were made here and not sent yet. The project has the others.
        let mut listed: HashSet<Id> = HashSet::new();
        let mut asked: Vec<(Vec<Card>, Vec<Id>)> = vec![Default::default()];
        for (plan, place) in &plans {
            let mine = plan.boxes.iter().chain([&place.in_box]).copied();
            let mine: Vec<Id> = mine
                .filter(|id| !listed.contains(id) && store.new_box(*id).is_some())
                .collect();
            listed.extend(&mine);
            // A file of more boxes than one request takes is named in several.
            for boxes in mine.chunks(BOXES).chain(mine.is_empty().then_some(&[][..])) {
                if asked.last().expect("has one").1.len() + boxes.len() > BOXES {
                    asked.push(Default::default());
                }
                let last = asked.last_mut().expect("has one");
                last.0.push(plan.card);
                last.1.extend(boxes);
            }
        }
        let mut awaited = Vec::new();
        for (files, boxes) in asked.iter().filter(|(files, _)| !files.is_empty()) {
            let mut sizes = Vec::with_capacity(boxes.len());
            for id in boxes {
                let size = store.new_box(*id).and_then(|path| path.metadata().ok());
                sizes.push((
                    *id,
                    size.ok_or("A box of a large file went away while it was sent. Try again.")?
                        .len(),
                ));
            }
            let started = self.start(files, &sizes)?;
            have.extend(started.have);
            awaited.extend(started.boxes);
        }
        // Somebody else may have sent the same file in other boxes. Then nobody needs these.
        let needed = plans
            .iter()
            .filter(|(plan, _)| !have.contains(&plan.card.id));
        let needed: HashSet<Id> = needed
            .flat_map(|(plan, at)| plan.boxes.iter().chain([&at.in_box]))
            .copied()
            .collect();
        awaited.retain(|awaited: &Awaited| {
            listed.contains(&awaited.id) && needed.contains(&awaited.id)
        });
        let (sent, all) = self.upload(&store, &awaited)?;
        let mut arrived: Vec<Id> = Vec::new();
        let mut still = Vec::new();
        let mut finish: Vec<&(Plan, Place)> = Vec::new();
        for found in &plans {
            let boxes = found.0.boxes.iter().chain([&found.1.in_box]).copied();
            if have.contains(&found.0.card.id) {
                arrived.extend(boxes);
            } else {
                finish.push(found);
            }
        }
        if !all {
            return Ok((
                sent,
                arrived,
                finish.iter().map(|(plan, _)| plan.card).collect(),
            ));
        }
        while !finish.is_empty() {
            let mut count = 0;
            let fits = |(plan, _): &&&(Plan, Place)| {
                count += plan.boxes.len() + 1;
                count <= FINISHED
            };
            let some = finish.iter().take_while(fits).count().max(1);
            let some: Vec<_> = finish.drain(..some).collect();
            let files: Vec<Value> = some
                .iter()
                .map(|(plan, at)| {
                    let place = PlanPlace {
                        in_box: at.in_box,
                        offset: at.offset,
                        length: at.stored,
                    };
                    json!({ "sha256": plan.card.id, "size": plan.card.size, "plan": place, "boxes": plan.boxes })
                })
                .collect();
            let answer = self.ask("finish", &json!({ "files": files }))?;
            match (answer.status, answer.code().as_deref()) {
                (200, _) => arrived.extend(
                    some.iter()
                        .flat_map(|(plan, at)| plan.boxes.iter().chain([&at.in_box])),
                ),
                (422, Some("missing_boxes")) => {
                    let missing: HashSet<Id> = answer.list("missing_boxes");
                    store.is_new_again(&missing)?;
                    for (plan, at) in some {
                        // The project no longer has a box that this file shares with an older version, and neither has this computer.
                        let lost = |id: &Id| missing.contains(id) && store.new_box(*id).is_none();
                        if plan.boxes.iter().chain([&at.in_box]).any(lost) {
                            project.fill_again(plan.card)?;
                        }
                        still.push(plan.card);
                    }
                }
                _ => return Err(answer.error()),
            }
        }
        Ok((sent, arrived, still))
    }

    /// Send boxes over several connections. Tells how many bytes went over, and whether all boxes arrived. If not, their links
    /// ended first.
    fn upload(&self, store: &Store, boxes: &[Awaited]) -> Result<(u64, bool)> {
        let sizes: Vec<u64> = boxes
            .iter()
            .map(|one| Some(store.new_box(one.id)?.metadata().ok()?.len()))
            .collect::<Option<_>>()
            .ok_or("A box of a large file went away while it was sent. Try again.")?;
        let total: u64 = sizes.iter().sum();
        let (next, ended) = (AtomicUsize::new(0), AtomicBool::new(false));
        let (sent, moved) = (AtomicU64::new(0), AtomicU64::new(0));
        let given_up: Mutex<Vec<usize>> = Mutex::default();
        let take = || {
            let again = given_up.lock().unwrap().pop();
            let new = || Some(next.fetch_add(1, Ordering::Relaxed)).filter(|n| *n < boxes.len());
            again.or_else(new)
        };
        // Once more when a box was given up in the very moment in which the others found nothing more to do.
        loop {
            let lanes = Lanes::new(boxes.len(), BOX as u64, &moved);
            lanes.run(&|lane| {
                while let Some(n) = take() {
                    // Bytes that have to go once more are taken back, and still say how fast the line is.
                    let count = |bytes: i64| {
                        moved.fetch_add(bytes.max(0) as u64, Ordering::Relaxed);
                        let done = sent.fetch_add(bytes as u64, Ordering::Relaxed);
                        let done = done.wrapping_add(bytes as u64);
                        self.api.task.step(Stage::Sending, done, total);
                    };
                    match self.put(store, &boxes[n], sizes[n], &count, &|| !lanes.goes_on(lane))? {
                        Put::Arrived => {}
                        Put::GivenUp => given_up.lock().unwrap().push(n),
                        Put::Ended => {
                            next.store(boxes.len(), Ordering::Relaxed);
                            ended.store(true, Ordering::Relaxed);
                            return Ok(false);
                        }
                    }
                    if !lanes.goes_on(lane) {
                        return Ok(true);
                    }
                }
                Ok(false)
            })?;
            if ended.load(Ordering::Relaxed) || given_up.lock().unwrap().is_empty() {
                break;
            }
        }
        Ok((sent.into_inner(), !ended.into_inner()))
    }

    /// Send one box. `count` hears of every byte, and `yields` tells when this connection is one too many.
    fn put(
        &self,
        store: &Store,
        one: &Awaited,
        size: u64,
        count: &(dyn Fn(i64) + Sync),
        yields: &(dyn Fn() -> bool + Sync),
    ) -> Result<Put> {
        let (address, ours) = self.api.address(&one.url)?;
        let path = store
            .new_box(one.id)
            .ok_or("A box of a large file went away while it was sent. Try again.")?;
        let mut wait = Wait::new(PATIENCE);
        loop {
            self.api.task.check()?;
            let mine = AtomicU64::new(0);
            let report = |bytes| {
                mine.fetch_add(bytes, Ordering::Relaxed);
                count(bytes as i64);
            };
            let take_back = || count(-(mine.load(Ordering::Relaxed) as i64));
            // A box of which a good part has gone goes on.
            let gives_up = || yields() && mine.load(Ordering::Relaxed) < size / 4;
            if gives_up() {
                return Ok(Put::GivenUp);
            }
            let mut body = Leaving {
                inner: Counted {
                    inner: File::open(&path)?,
                    task: self.api.task,
                    report: &report,
                },
                gives_up: &gives_up,
            };
            let mut request = Request::builder()
                .method(Method::PUT)
                .uri(address.as_str())
                .header("Content-Length", size);
            for (name, value) in &one.headers {
                request = request.header(name, value);
            }
            if ours {
                let token = self.api.session.token(self.api.task, PATIENCE)?;
                request = request
                    .header("Authorization", format!("Bearer {}", token.as_str()))
                    .header("X-Trunk-Client", client_name());
            }
            let request = request
                .body(SendBody::from_reader(&mut body))
                .map_err(|_| "Eng Academi sent an address that is not valid.")?;
            let answer = timed("send boxes", || {
                self.connection().run(request).and_then(Answer::read)
            });
            let (reason, at_least) = match answer {
                Ok(answer) => match answer.status {
                    200..=299 => return Ok(Put::Arrived),
                    403 | 404 | 410 if !ours => {
                        take_back();
                        return Ok(Put::Ended);
                    }
                    429 | 500 | 502..=504 => (answer.error(), answer.retry_after),
                    _ if ours => return Err(answer.error()),
                    // The disk of this computer lost some of the box. Without it, the file is put into boxes again.
                    400..=499 if gather::hash(&path)? != one.id => {
                        fs::remove_file(&path)?;
                        take_back();
                        return Ok(Put::Ended);
                    }
                    status => return Err(format!("The storage of the project did not accept a part of a large file (HTTP {status}). Try again. If it happens again, tell Eng Academi.").into()),
                },
                Err(_) if gives_up() => {
                    take_back();
                    return Ok(Put::GivenUp);
                }
                Err(e) => {
                    self.api.unreachable(e)?;
                    (Error::new(Kind::Offline, "The connection was lost during the upload. Run trunk push again, and it goes on from where it stopped."), None)
                }
            };
            take_back();
            wait.pause(self.api.task, reason, at_least)?;
        }
    }
}

/// A box on its way, which stops when its connection is one too many.
struct Leaving<'a, R> {
    inner: R,
    gives_up: &'a dyn Fn() -> bool,
}

impl<R: Read> Read for Leaving<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if (self.gives_up)() {
            return Err(std::io::ErrorKind::ConnectionAborted.into());
        }
        self.inner.read(buffer)
    }
}

/// Requests for these pieces: boxes in the order in which the files need them, neighbours together.
fn into_runs(jobs: &[Job], total: u64) -> Vec<Run> {
    let most = (total / 16).clamp(*RUN.start(), *RUN.end()) as u32;
    let mut order: HashMap<Id, usize> = HashMap::new();
    for job in jobs {
        let next = order.len();
        order.entry(job.in_box).or_insert(next);
    }
    let mut jobs = jobs.to_vec();
    jobs.sort_by_key(|job| (order[&job.in_box], job.offset));
    let mut runs: Vec<Run> = Vec::new();
    for job in jobs {
        match runs.last_mut() {
            // The same piece twice in one file, or in two, is asked for twice: it is small, and rare.
            Some(run)
                if run.in_box == job.in_box
                    && job.offset >= run.end()
                    && job.offset - run.end() <= GAP
                    && job.offset - run.jobs[0].offset < most =>
            {
                run.jobs.push(job);
            }
            _ => runs.push(Run {
                in_box: job.in_box,
                jobs: vec![job],
            }),
        }
    }
    runs
}

impl Project {
    /// Put a file into boxes, all of it: the project lacks some that an earlier version shares, or Git LFS made the card and
    /// nobody has put the file into boxes yet.
    fn fill_again(&self, card: Card) -> Result<(Plan, Place)> {
        let _lock = self.lock()?;
        let record = self.large_record();
        let from_lfs = self.store().of_git_lfs(card);
        let here = record
            .known(self.root())
            .into_iter()
            .find(|(_, id)| *id == card.id)
            .map(|(path, _)| path);
        let path = match here.or(from_lfs) {
            Some(path) => path,
            None => {
                self.gather_here(&record, &[card], &Task::quiet())?;
                self.whole(&record, card)?
                    .ok_or_else(|| self.is_nowhere(card))?
            }
        };
        let store = self.store();
        let making = store.making()?;
        let (filled, made) = fill(&[&path], making.path(), &Known::new(), &|_| true)
            .map_err(|(_, e)| problem(e, None))?;
        let filled = filled.into_iter().next().expect("one file");
        if filled.plan.card != card {
            return Err(
                "A large file changed while it was sent. Commit it, then push again.".into(),
            );
        }
        store.keep(&made, making.path())?;
        store.keep_plan(&filled.plan, filled.at)?;
        Ok((filled.plan, filled.at))
    }

    fn is_nowhere(&self, card: Card) -> Error {
        let index = self.repo.index().ok();
        let held = index.and_then(|index| self.held(&index).ok());
        let mut held = held.unwrap_or_default().into_iter();
        let path = held.find(|(_, held)| held.card == card);
        let name = path.map_or("a file of an earlier revision".into(), |(path, _)| {
            plain(&folder::path_from(&path).to_string_lossy())
        });
        Error::new(Kind::NotFound, format!("The contents of {name} ({}) are neither on this computer nor in the cloud. Whoever has the file can commit it again.", size(card.size)))
    }
}
