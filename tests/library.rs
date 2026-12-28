//! The library as the desktop app uses it: typed results, progress, cancellation, and one session for many tasks.
//! Only one test here talks to a service, because the session comes from this process's environment.
#![cfg(feature = "development-api")]
mod support;
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    io::Write,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};
use support::{
    service::Fault,
    world::{Copy, World},
};
use trunk::{
    cloud::{self, Changed, Which},
    large,
    merge::Merged,
    sync::{self, What},
    working_files::Take,
    Cancel, Kind, Progress, Project, Session, Stage, Task,
};

const BOARD: &str = include_str!("../crates/files/tests/fixtures/rlc.kicad_pcb");

fn board(text: &str) -> String {
    serde_json::json!({"format": "engacademi.pcb.project.v1", "design": {"title": "RLC"}, "document": {"format": "engacademi.kicad.document.v1",
        "board": text, "project": "{\"net_settings\":{}}", "rules": null, "bindings": {}, "components": [], "circuitHash": null}})
    .to_string()
}

/// A task that somebody stops in the middle of this stage.
fn stopped_at(at: Stage) -> Task {
    let handle = Arc::new(OnceLock::<Cancel>::new());
    let stop = handle.clone();
    let task = Task::new(move |progress| {
        if matches!(progress, Progress::Step { stage, .. } if *stage == at) {
            stop.get().unwrap().cancel();
        }
    });
    handle.set(task.cancel_handle()).ok();
    task
}

/// How far each stage came, and of how much.
type Seen = Arc<Mutex<HashMap<Stage, (u64, u64)>>>;

/// A task that remembers it.
fn watched() -> (Task, Seen) {
    let seen = Arc::new(Mutex::new(HashMap::new()));
    let log = seen.clone();
    let task = Task::new(move |progress| {
        if let Progress::Step { stage, done, total } = progress {
            let mut log = log.lock().unwrap();
            let last: &mut (u64, u64) = log.entry(*stage).or_default();
            *last = (last.0.max(*done), *total);
        }
    });
    (task, seen)
}

/// Every step with a large file tells how far it is, and a person can stop it. Then nothing is half done, and the next try
/// goes on.
fn a_large_file(world: &World, project: &Project, session: &Session) {
    let size = 12_000_000;
    let scan: Vec<u8> = (0..size / 8)
        .flat_map(|n: u64| (n.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ n).to_le_bytes())
        .collect();
    let file = project.root().join("scan.e57");
    fs::write(&file, &scan).unwrap();
    let stop = project
        .commit_with("Scan", &stopped_at(Stage::Saving))
        .unwrap_err();
    assert_eq!(stop.kind(), Kind::Cancelled, "{stop}");
    let status = project.status().unwrap();
    assert!(status.files.iter().any(|f| f.path == Path::new("scan.e57")));
    let (task, seen) = watched();
    let made = project.commit_with("Scan", &task).unwrap();
    assert_eq!(made.large[0].after, Some(size));
    assert_eq!(seen.lock().unwrap()[&Stage::Saving], (size, size));

    let push = |task: &Task| sync::push(project, session, What::Branch(None), false, task);
    let stop = push(&stopped_at(Stage::Sending)).unwrap_err();
    assert_eq!(stop.kind(), Kind::Cancelled, "{stop}");
    push(&Task::quiet()).unwrap();

    let there = world.folder.path().join("cy");
    let clone = |without: bool, task: &Task| {
        sync::clone_with(session, "motor", &there, None, without, task)
    };
    let stop = clone(false, &stopped_at(Stage::Receiving)).unwrap_err();
    assert_eq!(stop.kind(), Kind::Cancelled, "{stop}");
    assert!(!there.exists());
    let cloned = clone(true, &Task::quiet()).unwrap();
    assert_eq!(
        (
            cloned.away.len(),
            cloned.away[0].size,
            cloned.away[0].wanted
        ),
        (1, size, false)
    );
    let cy = Project::open(&there).unwrap();
    assert_eq!(cy.away().unwrap(), cloned.away);
    let get = |task: &Task| large::get(&cy, session, &[], task);
    let stop = get(&stopped_at(Stage::Receiving)).unwrap_err();
    assert_eq!(stop.kind(), Kind::Cancelled, "{stop}");
    assert!(!there.join("scan.e57").exists() && cy.status().unwrap().files.is_empty());
    let (task, seen) = watched();
    assert_eq!(get(&task).unwrap().len(), 1);
    let (done, total) = seen.lock().unwrap()[&Stage::Receiving];
    assert!(done == total && total > 0, "{done} of {total}");
    assert!(fs::read(there.join("scan.e57")).unwrap() == scan);

    // Many files are brought in groups, and the progress is that of all of them together.
    cy.set_identity("Cy", "cy@example.org").unwrap();
    fs::create_dir(there.join("scans")).unwrap();
    for n in 0..40u32 {
        let file = fs::File::create(there.join(format!("scans/{n}.e57"))).unwrap();
        file.set_len(8_400_000).unwrap();
        (&file).write_all(&n.to_le_bytes()).unwrap();
    }
    cy.commit("Forty scans, nearly empty").unwrap();
    sync::push(&cy, session, What::Branch(None), false, &Task::quiet()).unwrap();
    let totals = Arc::new(Mutex::new(BTreeSet::new()));
    let log = totals.clone();
    let task = Task::new(move |progress| {
        if let Progress::Step {
            stage: Stage::Receiving,
            total,
            ..
        } = progress
        {
            log.lock().unwrap().insert(*total);
        }
    });
    let everything = world.folder.path().join("dee");
    sync::clone_with(session, "motor", &everything, None, false, &task).unwrap();
    assert_eq!(fs::read_dir(everything.join("scans")).unwrap().count(), 40);
    let totals = totals.lock().unwrap();
    assert!(
        totals.len() <= 2,
        "one for the revisions and one for the files, not {totals:?}"
    );
    sync::pull(project, session, false, &Task::quiet()).unwrap();
    assert_eq!(
        fs::read_dir(project.root().join("scans")).unwrap().count(),
        40
    );
}

/// A session serves many threads at once. A project belongs to one at a time.
#[test]
fn threads_can_use_it() {
    fn moves<T: Send>() {}
    fn is_shared<T: Send + Sync>() {}
    moves::<Project>();
    is_shared::<Session>();
    is_shared::<Task>();
}

#[test]
fn a_window_can_be_built_on_it() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    ada.write("rlc.eapcb.json", board(BOARD));
    ada.ok(&["commit", "-m", "A board"]);
    ada.ok(&["push"]);
    let Copy(_, folder) = world.clone("bo");
    std::env::set_var("TRUNK_TOKEN", support::TOKEN);
    std::env::set_var("TRUNK_API_URL", &world.service.address);
    let session = Session::restore().unwrap();
    let quiet = Task::quiet();

    // Ada moves a part, and so does Bo, who also has an edit that is not committed.
    let moved = |by: &str| BOARD.replacen("(at ", &format!("(at {by}"), 1);
    ada.write("rlc.kicad_pcb", moved("1"));
    ada.save("README.md", "Ada\n", "Ada's place");
    ada.ok(&["push"]);
    let project = Project::open(&folder).unwrap();
    fs::write(folder.join("rlc.kicad_pcb"), moved("2")).unwrap();
    project.commit("Bo's place").unwrap();
    fs::write(folder.join("amp.cir"), "R1 in out 9k\n").unwrap();

    assert!(cloud::refresh(&project, Ok(&session), &quiet)
        .unwrap()
        .is_none());
    let beside = project.beside_cloud().unwrap();
    assert_eq!(
        (beside.push, beside.pull, beside.to_pull[0].author.as_str()),
        (1, 1, "Ada")
    );
    let shown: Vec<_> = beside
        .files
        .iter()
        .map(|f| {
            (
                f.path.to_str().unwrap(),
                f.changed,
                f.uncommitted,
                f.design.is_some(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("README.md", Changed::Cloud, false, false),
            ("amp.cir", Changed::Here, true, false),
            ("rlc.kicad_pcb", Changed::Both, false, true)
        ]
    );
    let both = beside
        .files
        .iter()
        .find(|f| f.changed == Changed::Both)
        .unwrap();
    assert!(
        !both.changes_here.is_empty()
            && !both.changes_cloud.is_empty()
            && both.cloud_author.as_deref() == Some("Ada")
    );
    let version = |which| {
        project
            .contents(&both.path, which)
            .unwrap()
            .map(|bytes| String::from_utf8(bytes).unwrap())
    };
    assert_eq!(
        [
            version(Which::Working),
            version(Which::Committed),
            version(Which::Cloud)
        ],
        [Some(moved("2")), Some(moved("2")), Some(moved("1"))]
    );

    // A sync stops for what is not committed, then for the conflict, and a person settles it.
    let refused = sync::sync(&project, &session, true, &quiet).unwrap_err();
    assert_eq!(
        (refused.kind(), refused.files()),
        (Kind::Conflict, &["amp.cir".to_owned()][..]),
        "{refused}"
    );
    project.commit("Another resistor").unwrap();
    let conflict = sync::sync(&project, &session, true, &quiet).unwrap_err();
    assert_eq!(
        (conflict.kind(), conflict.files()),
        (Kind::Conflict, &["rlc.kicad_pcb".to_owned()][..]),
        "{conflict}"
    );
    let open = project.conflicts().unwrap();
    assert!(project.status().unwrap().merging && open.len() == 1);
    project
        .resolve(&[open[0].path.clone()], Take::Mine)
        .unwrap();
    assert!(matches!(
        project.finish_merge().unwrap(),
        Merged::Combined { .. }
    ));

    // The push reports how far it is.
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let watched = Task::new(move |progress| log.lock().unwrap().push(progress.clone()));
    let (pulled, pushed) = sync::sync(&project, &session, false, &watched).unwrap();
    assert!(pulled.unwrap().commits.is_empty() && pushed.unwrap().commits > 0);
    let sent = seen.lock().unwrap().iter().rev().find_map(|p| match p {
        Progress::Step {
            stage: Stage::Sending,
            done,
            total,
        } => Some((*done, *total)),
        _ => None,
    });
    assert!(
        sent.is_some_and(|(done, total)| done == total && total > 0),
        "{sent:?}"
    );

    // A task that is cancelled ends at once, changes nothing, and leaves the session as good as before.
    project.create_branch("tune", None).unwrap();
    world
        .service
        .fault("trunk/push", Fault::Stall(Duration::from_secs(15)));
    let task = Task::quiet();
    let stop = task.cancel_handle();
    let started = Instant::now();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        stop.cancel();
    });
    let stopped =
        sync::push(&project, &session, What::Branch(Some("tune")), false, &task).unwrap_err();
    assert_eq!(stopped.kind(), Kind::Cancelled, "{stopped}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(project.shared_branches().unwrap().len(), 1);
    assert_eq!(
        sync::push(
            &project,
            &session,
            What::Branch(Some("tune")),
            false,
            &quiet
        )
        .unwrap()
        .branches,
        ["tune"]
    );
    session.check(&quiet).unwrap();
    a_large_file(&world, &project, &session);

    // Stopping one task leaves the others alone, whether they wait for an answer just then or come later.
    world
        .service
        .fault("trunk/sync", Fault::Stall(Duration::from_secs(15)));
    let stop = Task::quiet();
    sync::push(&project, &session, What::Tags, false, &stop).unwrap();
    let stop = stop.cancel_handle();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        stop.cancel();
    });
    let started = Instant::now();
    let offline = cloud::refresh(&project, Ok(&session), &quiet).unwrap();
    assert!(
        offline.is_none() && started.elapsed() < Duration::from_secs(4),
        "{offline:?} {:?}",
        started.elapsed()
    );
    assert!(cloud::refresh(&project, Ok(&session), &quiet)
        .unwrap()
        .is_none());

    // Out of reach: the last known state, and why.
    for _ in 0..2 {
        world.service.fault("trunk/sync", Fault::Hang);
    }
    let why = cloud::refresh(&project, Ok(&session), &quiet)
        .unwrap()
        .unwrap();
    assert_eq!(why.kind(), Kind::Offline);
    assert!(project.beside_cloud().unwrap().files.is_empty());

    project
        .choose_file_type(trunk_files::Kind::Board, "light", false, &quiet)
        .unwrap();
    let types = project.file_types().unwrap();
    assert!(types.linked && types.not_sent && types.effective["board"] == "light");
    assert_eq!(types.present, ["board"]);
    assert!(folder.join("rlc.eapcb.json").exists() && !folder.join("rlc.kicad_pcb").exists());
}
