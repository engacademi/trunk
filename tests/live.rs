//! Following a project through the live stream: what is heard, what happens without a network, and that nothing stays behind.
#![cfg(feature = "development-api")]
mod support;
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use support::world::World;
use trunk::{
    live::{follow, Follower, Heard},
    Project, Session,
};

/// Wait for the next thing that is heard, or for as long as nothing may be.
fn next(follower: &Follower, within: Duration) -> Option<Heard> {
    let until = Instant::now() + within;
    loop {
        match follower.heard() {
            None if Instant::now() < until => thread::sleep(Duration::from_millis(5)),
            heard => return heard,
        }
    }
}
fn soon(what: &str, done: impl Fn() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(3), "{what}");
        thread::sleep(Duration::from_millis(5));
    }
}

const SOON: Duration = Duration::from_secs(3);

#[test]
fn a_push_is_heard_at_once_and_nothing_stays_behind() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    std::env::set_var("TRUNK_TOKEN", support::TOKEN);
    std::env::set_var("TRUNK_API_URL", &world.service.address);
    let session = Arc::new(Session::restore().unwrap());
    let project = Project::open(&ada.1).unwrap();
    let first = world.service.state().version;
    // The closure lives as long as the thread, so counting its owners tells whether the thread is gone.
    let alive = Arc::new(());
    let start = || {
        let woken = alive.clone();
        follow(&project, session.clone(), move || drop(woken.clone())).unwrap()
    };
    let streams = || world.service.state().streams;
    let gone = || Arc::strong_count(&alive) == 1 && streams() == 0;

    let follower = start();
    assert_eq!(next(&follower, SOON), Some(Heard::Version(first)));
    ada.save("amp.cir", "R1 in out 2k\n.end\n", "Heavier");
    ada.ok(&["push"]);
    let since = Instant::now();
    assert_eq!(next(&follower, SOON), Some(Heard::Version(first + 1)));
    assert!(
        since.elapsed() < Duration::from_millis(500),
        "{:?}",
        since.elapsed()
    );

    // Its time is up: a new link, a new connection, and not a word about it.
    world.service.requests("live-url");
    world.service.state().endings.push_back("renew");
    assert_eq!(next(&follower, SOON), Some(Heard::Version(first + 1)));
    assert_eq!(world.service.requests("live-url"), 1);

    // A connection that breaks is back soon and by the same link. Longer than some seconds without one is said once.
    world.service.state().endings.push_back("restart");
    assert_eq!(next(&follower, SOON), Some(Heard::Version(first + 1)));
    world.service.state().down = true;
    assert_eq!(next(&follower, Duration::from_secs(9)), Some(Heard::Lost));
    assert_eq!(next(&follower, Duration::from_millis(500)), None);
    world.service.state().down = false;
    follower.hurry();
    let since = Instant::now();
    assert_eq!(next(&follower, SOON), Some(Heard::Version(first + 1)));
    assert!(
        since.elapsed() < Duration::from_secs(1),
        "{:?}",
        since.elapsed()
    );

    // Whoever stops looking leaves no thread and no connection behind, also while there is no network.
    drop(follower);
    soon("the stream is closed", gone);
    world.service.state().down = true;
    let follower = start();
    assert_eq!(next(&follower, Duration::from_millis(300)), None);
    drop(follower);
    soon("the thread is gone", gone);
    world.service.state().down = false;

    // Without access there is nothing to follow, whether that is known at once or later.
    let follower = start();
    assert_eq!(next(&follower, SOON), Some(Heard::Version(first + 1)));
    world.service.state().endings.push_back("access");
    assert_eq!(next(&follower, SOON), Some(Heard::Ended));
    soon("a stream that ended is closed", gone);
    world.service.state().not_found = true;
    let refused = start();
    assert_eq!(next(&refused, SOON), Some(Heard::Ended));
    soon("a refused one never began", gone);
    drop(session);
}
