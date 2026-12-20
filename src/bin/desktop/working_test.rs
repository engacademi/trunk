//! Exercise the actual egui controls and verify both committed and unstaged bytes with Git.
use super::{Desktop, Page};
use eframe::egui;
use std::{
    fs,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

struct Panel {
    app: Desktop,
    ctx: egui::Context,
    labels: Vec<(String, egui::Pos2)>,
}

impl Panel {
    fn frame(&mut self, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100., 800.),
            )),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let output = self.ctx.run(input, |ctx| {
            app.session.poll(ctx);
            app.poll(ctx);
            egui::CentralPanel::default().show(ctx, |ui| app.worktree(ui));
        });
        self.labels = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5))
                }
                _ => None,
            })
            .collect();
    }

    fn wait(&mut self, condition: impl Fn(&Self) -> bool) {
        let until = Instant::now() + Duration::from_secs(12);
        loop {
            self.frame(vec![]);
            if self.app.job.is_none() && condition(self) {
                return;
            }
            assert!(
                Instant::now() < until,
                "Controls did not settle: {:?}, {}",
                self.labels,
                self.app.notice
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn click(&mut self, label: &str) {
        let pos = self
            .labels
            .iter()
            .find(|(s, _)| s == label)
            .unwrap_or_else(|| panic!("Missing {label}: {:?}", self.labels))
            .1;
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }]);
        }
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "Git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
#[ignore = "Runs with the isolated loopback account in validation/capture_windows.py"]
fn inspect_history_and_commit_only_staged_file() {
    let api = trunk::account::api_base().unwrap();
    assert_eq!(
        api.host_str(),
        Some("127.0.0.1"),
        "Run with the loopback test account"
    );
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    git(dir, &["init", "--initial-branch=main", "--template="]);
    for (key, value) in [
        ("user.name", "engacademi"),
        ("user.email", "admin@engacademi.org"),
        ("credential.username", "engacademi"),
        ("core.autocrlf", "false"),
        ("commit.gpgsign", "false"),
        ("trunk.repositoryVersion", "1"),
    ] {
        git(dir, &["config", "--local", key, value]);
    }
    fs::write(dir.join("a.cir"), b"R1 in 0 10k\n").unwrap();
    fs::write(dir.join("b.csv"), b"f,v\n1,3\n").unwrap();
    git(dir, &["add", "--all"]);
    for key in ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"] {
        assert!(git(dir, &["var", key]).starts_with("engacademi <admin@engacademi.org> "));
    }
    git(dir, &["commit", "-m", "Baseline"]);
    let initial = git(dir, &["rev-parse", "HEAD"]).trim().to_owned();
    fs::write(dir.join("a.cir"), b"R1 in 0 20k\n").unwrap();
    fs::write(dir.join("b.csv"), b"f,v\n1,4\n").unwrap();
    let mut panel = Panel {
        app: Desktop {
            root: Some(dir.to_owned()),
            page: Page::Worktree,
            ..Desktop::default()
        },
        ctx: Default::default(),
        labels: vec![],
    };
    panel.wait(|p| p.app.session.credential().is_some());
    panel.app.refresh();
    panel.wait(|p| p.app.status.len() == 2);
    panel.click("History");
    panel.wait(|p| p.app.history_list && p.app.inspect_text.contains("Baseline"));
    let row = panel
        .labels
        .iter()
        .find(|(s, _)| s.starts_with(&initial[..8]) && s.ends_with("Baseline"))
        .unwrap()
        .0
        .clone();
    panel.click(&row);
    panel.wait(|p| {
        p.app.inspected_commit.as_deref() == Some(initial.as_str())
            && p.app.inspect_text.contains("Baseline")
    });
    assert!(panel.app.inspect_text.contains("a.cir") && panel.app.inspect_text.contains("b.csv"));
    panel.click("Stage");
    panel.wait(|p| p.labels.iter().any(|(s, _)| s == "Commit staged"));
    assert_eq!(
        git(dir, &["diff", "--cached", "--name-only"]).trim(),
        "a.cir"
    );
    panel.click("Commit message");
    panel.frame(vec![egui::Event::Text("Revise resistor".into())]);
    assert_eq!(panel.app.message, "Revise resistor");
    panel.click("Commit staged");
    panel.wait(|p| p.app.status.len() == 1);
    assert_eq!(git(dir, &["show", "HEAD:a.cir"]), "R1 in 0 20k\n");
    assert_eq!(git(dir, &["show", "HEAD:b.csv"]), "f,v\n1,3\n");
    assert_eq!(fs::read(dir.join("b.csv")).unwrap(), b"f,v\n1,4\n");
    assert_eq!(git(dir, &["status", "--porcelain"]).trim_end(), " M b.csv");
    assert_eq!(
        git(dir, &["log", "-1", "--format=%s"]).trim(),
        "Revise resistor"
    );
}
