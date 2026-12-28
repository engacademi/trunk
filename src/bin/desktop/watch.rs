//! When to ask the cloud for news. While somebody looks at the window, the live stream says so at once, and nobody asks for
//! nothing. Without a stream Trunk asks now and then.
use super::background::Load;
use eframe::egui;
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use trunk::{
    live::{self, Follower, Heard},
    Error, Project, Session,
};

/// How long a window that nobody looks at stays connected.
const AWAY: Duration = Duration::from_secs(60);
/// How often to ask without a stream.
const ASK: Duration = Duration::from_secs(120);
/// A window is drawn every few seconds. After a longer gap the computer has slept, and its connections are dead.
const SLEPT: Duration = Duration::from_secs(30);

pub struct Watch {
    follower: Option<Follower>,
    starting: Load<Result<Follower, Error>>,
    /// The stream is connected.
    following: bool,
    /// It was, or should be, and nobody has answered for some seconds.
    lost: bool,
    /// This account cannot follow the project, or the service does not know how.
    refused: bool,
    /// The version that the stream told of last, until it was compared with the page.
    told: Option<u64>,
    /// When to ask next. None while the stream would tell.
    due: Option<Instant>,
    /// Questions without an answer, one after the other.
    in_vain: u32,
    /// Since when nobody looks at the window.
    away: Option<Instant>,
    /// When the window was drawn last. This clock goes on while a computer sleeps.
    drawn: SystemTime,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Connection {
    /// The stream is there, or about to be.
    Fine,
    Lost,
    /// Trunk asks now and then, so the page may be some minutes old.
    Without,
}

/// What the window knows about the project and the person now.
pub struct Now<'a> {
    pub root: &'a Path,
    /// None while nobody is signed in or the folder is not connected.
    pub session: Option<&'a Arc<Session>>,
    pub focused: bool,
    /// The version of the project that the page shows.
    pub shown: Option<u64>,
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            follower: None,
            starting: Load::default(),
            following: false,
            lost: false,
            refused: false,
            told: None,
            due: Some(Instant::now()),
            in_vain: 0,
            away: None,
            drawn: SystemTime::now(),
        }
    }
}

impl Watch {
    /// What there is to say about the connection. Nothing, as long as it does its work.
    pub fn connection(&self) -> Connection {
        match (self.lost, self.refused) {
            (true, _) => Connection::Lost,
            (_, true) => Connection::Without,
            _ => Connection::Fine,
        }
    }

    /// The person wants to know now.
    pub fn hurry(&mut self) {
        (self.due, self.in_vain, self.refused) = (Some(Instant::now()), 0, false);
        if let Some(follower) = &self.follower {
            follower.hurry();
        }
    }

    /// Whether to ask the cloud now.
    pub fn tick(&mut self, ctx: &egui::Context, now: &Now) -> bool {
        self.look_up(now.focused);
        let time = Instant::now();
        let Some(session) = now.session else {
            *self = Self {
                drawn: self.drawn,
                away: self.away,
                ..Self::default()
            };
            return false;
        };
        if self.away.is_some_and(|since| time - since > AWAY) {
            // Whoever comes back is asked for at once.
            self.leave();
            self.due = Some(time);
            return false;
        }
        self.listen(ctx, now.root, session);
        // One piece of news leads to one question. When that has no answer, the pauses between questions count again.
        if self
            .told
            .take()
            .is_some_and(|version| Some(version) != now.shown)
        {
            self.due = Some(time);
        }
        let Some(due) = self.due else { return false };
        ctx.request_repaint_after(due.saturating_duration_since(time));
        due <= time
    }

    /// Notice who looks at the window, and a computer that has slept.
    fn look_up(&mut self, focused: bool) {
        let time = Instant::now();
        let gap = SystemTime::now()
            .duration_since(self.drawn)
            .unwrap_or_default();
        self.drawn = SystemTime::now();
        if gap > SLEPT {
            self.leave();
            self.due = Some(time);
        }
        if !focused {
            self.away = self.away.or(Some(time));
        } else if self.away.take().is_some() && !self.following {
            self.hurry();
        }
    }

    fn leave(&mut self) {
        (self.follower, self.told) = (None, None);
        (self.following, self.lost) = (false, false);
        self.starting = Load::default();
    }

    fn listen(&mut self, ctx: &egui::Context, root: &Path, session: &Arc<Session>) {
        if self.follower.is_none() && !self.starting.running() && !self.refused {
            let (root, session, window) = (root.to_owned(), session.clone(), ctx.clone());
            self.starting.start(ctx, move || {
                live::follow(&Project::open(&root)?, session, move || {
                    window.request_repaint()
                })
            });
        }
        match self.starting.answer() {
            Some(Ok(follower)) => self.follower = Some(follower),
            Some(Err(_)) => self.refused = true,
            None => {}
        }
        while let Some(heard) = self.follower.as_ref().and_then(Follower::heard) {
            self.hear(heard);
        }
    }

    fn hear(&mut self, heard: Heard) {
        let time = Instant::now();
        match heard {
            Heard::Version(version) => {
                (self.told, self.lost) = (Some(version), false);
                if !self.following {
                    self.following = true;
                    // After questions in vain one more has to follow, even when nothing is new. Its answer is what takes
                    // away the line that says that the cloud cannot be reached.
                    self.due = if self.in_vain > 0 {
                        Some(time)
                    } else {
                        self.due.filter(|due| *due <= time)
                    };
                }
            }
            Heard::Lost => {
                (self.following, self.lost) = (false, true);
                self.due = Some(time);
            }
            Heard::Ended => {
                self.leave();
                (self.refused, self.due) = (true, Some(time));
            }
        }
    }

    /// The cloud was asked. `answered` tells whether it could be reached.
    pub fn asked(&mut self, answered: bool) {
        self.in_vain = if answered { 0 } else { self.in_vain + 1 };
        let pause = match (answered, self.following) {
            (true, true) => {
                self.due = None;
                return;
            }
            (true, false) => ASK,
            (false, _) => live::pause(self.in_vain + 2, ASK),
        };
        self.due = Some(Instant::now() + pause);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Arc<Session> {
        std::env::set_var("TRUNK_TOKEN", "fixture-bearer");
        std::env::set_var("TRUNK_API_URL", "http://127.0.0.1:9");
        Arc::new(Session::restore().unwrap())
    }

    #[test]
    fn it_asks_once_more_when_the_network_is_back() {
        let mut watch = Watch::default();
        watch.hear(Heard::Version(7));
        watch.asked(true);
        assert_eq!(watch.due, None, "it follows, so nobody has to ask");
        watch.hear(Heard::Lost);
        watch.asked(false);
        assert!(
            watch.due.is_some_and(|due| due > Instant::now()),
            "a pause after a question in vain"
        );
        // The same version as before: nothing is new, and still the window has to learn that the cloud is back.
        watch.hear(Heard::Version(7));
        assert!(watch.due.is_some_and(|due| due <= Instant::now()));
        watch.asked(true);
        assert_eq!(watch.due, None);
        // Without a question in vain, a connection that came back asks for nothing.
        watch.hear(Heard::Lost);
        watch.asked(true);
        watch.hear(Heard::Version(7));
        assert_eq!(watch.due, None);
    }

    #[test]
    #[cfg(feature = "development-api")]
    fn it_asks_when_it_cannot_follow_and_is_quiet_when_it_can() {
        let (ctx, session) = (egui::Context::default(), session());
        let nowhere = tempfile::tempdir().unwrap();
        let now = |shown| Now {
            root: nowhere.path(),
            session: Some(&session),
            focused: true,
            shown,
        };
        let mut watch = Watch::default();
        assert!(watch.tick(&ctx, &now(None)), "at the start");
        watch.asked(true);
        // This folder is no project, so there is nothing to follow, and the next question comes much later.
        std::thread::sleep(Duration::from_millis(200));
        assert!(!watch.tick(&ctx, &now(Some(3))));
        assert!(watch.due.unwrap() > Instant::now() + Duration::from_secs(100));
        assert_eq!(watch.connection(), Connection::Without);

        // With a stream nobody asks, until it tells of another version than the one on the page.
        (watch.following, watch.told) = (true, Some(3));
        watch.asked(true);
        assert!(!watch.tick(&ctx, &now(Some(3))) && watch.due.is_none());
        watch.told = Some(4);
        assert!(watch.tick(&ctx, &now(Some(3))));
        // A service that is busy just then is not asked again before a pause.
        watch.asked(false);
        assert!(!watch.tick(&ctx, &now(Some(3))) && watch.due.is_some());
        watch.asked(true);
        assert!(!watch.tick(&ctx, &now(Some(4))) && watch.due.is_none());

        // Nobody is asked again and again while there is no network.
        watch.following = false;
        watch.asked(false);
        let first = watch.due.unwrap() - Instant::now();
        assert!(
            (Duration::from_secs(3)..Duration::from_secs(13)).contains(&first),
            "{first:?}"
        );
        (0..9).for_each(|_| watch.asked(false));
        assert!(watch.due.unwrap() - Instant::now() > Duration::from_secs(50));
        watch.hurry();
        assert!(watch.tick(&ctx, &now(Some(4))));
    }

    #[test]
    #[cfg(feature = "development-api")]
    fn a_window_that_nobody_looks_at_goes_quiet_and_a_computer_that_slept_looks_again() {
        let (ctx, session) = (egui::Context::default(), session());
        let nowhere = tempfile::tempdir().unwrap();
        let now = |focused| Now {
            root: nowhere.path(),
            session: Some(&session),
            focused,
            shown: Some(3),
        };
        let mut watch = Watch {
            following: true,
            refused: true,
            due: None,
            ..Watch::default()
        };
        assert!(
            !watch.tick(&ctx, &now(false)) && watch.following,
            "a glance at another window changes nothing"
        );
        watch.away = Some(Instant::now() - AWAY - Duration::from_secs(1));
        watch.told = Some(4);
        assert!(
            !watch.tick(&ctx, &now(false)) && !watch.following,
            "nobody looks, so nobody asks"
        );
        assert!(watch.tick(&ctx, &now(true)), "somebody is back");

        let mut watch = Watch {
            following: true,
            refused: true,
            due: None,
            ..Watch::default()
        };
        watch.drawn = SystemTime::now() - SLEPT - Duration::from_secs(1);
        assert!(watch.tick(&ctx, &now(true)) && !watch.following);
        // Signed out, there is nobody to ask for.
        assert!(!watch.tick(
            &ctx,
            &Now {
                session: None,
                ..now(true)
            }
        ));
    }
}
