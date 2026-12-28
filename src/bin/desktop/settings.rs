//! What the app remembers between two starts. Losing it costs nothing but convenience.
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub window: Window,
    /// The project that was open last. None after the person went back to their projects.
    pub last: Option<PathBuf>,
    /// Copies on this computer, the last used first.
    pub copies: Vec<Copy>,
    /// Where new copies go.
    pub folder: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Window {
    pub size: Option<[f32; 2]>,
    pub place: Option<[f32; 2]>,
    pub maximized: bool,
    pub zoom: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Copy {
    pub path: PathBuf,
    pub title: String,
    #[serde(default)]
    pub slug: Option<String>,
}

const COPIES: usize = 40;
const FILE: &str = "desktop.json";

impl Settings {
    pub fn load() -> Self {
        fs::read(trunk::session::data_folder().join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }
    fn save(&self) -> std::io::Result<()> {
        let folder = trunk::session::data_folder();
        fs::create_dir_all(&folder)?;
        let mut part = tempfile::NamedTempFile::new_in(&folder)?;
        std::io::Write::write_all(&mut part, &serde_json::to_vec_pretty(self)?)?;
        part.persist(folder.join(FILE))?;
        Ok(())
    }

    /// Remember a copy that was opened, in front of the others.
    pub fn opened(&mut self, copy: Copy) {
        self.last = Some(copy.path.clone());
        self.copies.retain(|c| c.path != copy.path);
        self.copies.insert(0, copy);
        self.copies.truncate(COPIES);
    }
    /// This computer's copy of a project, if it is still there.
    pub fn copy_of(&self, slug: &str) -> Option<&Copy> {
        self.copies
            .iter()
            .find(|c| c.slug.as_deref() == Some(slug) && is_copy(&c.path))
    }
    /// A folder people find again, outside the folders that other programs keep in step with a cloud of their own.
    pub fn new_copies(&self) -> PathBuf {
        self.folder
            .clone()
            .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join("Eng Academi"))
    }
}

/// Where a window begins and how long it is, in one direction, so that it fits between the edges of a screen. A few points
/// beyond them are the frame, which Windows does not show.
#[cfg(any(windows, test))]
pub fn within(window: (i32, i32), screen: (i32, i32)) -> (i32, i32) {
    const FRAME: i32 = 16;
    let length = window.1 - window.0;
    if window.0 >= screen.0 - FRAME && window.1 <= screen.1 + FRAME {
        return (window.0, length);
    }
    let length = length.min(screen.1 - screen.0);
    (window.0.clamp(screen.0, screen.1 - length), length)
}

pub fn is_copy(path: &Path) -> bool {
    path.join(".git").exists()
}

/// Writes the settings a moment after they changed, and when the window closes.
#[derive(Default)]
pub struct Keeper {
    pub now: Settings,
    saved: Settings,
    changed: Option<Instant>,
}

impl Keeper {
    pub fn load() -> Self {
        let now = Settings::load();
        Self {
            saved: now.clone(),
            now,
            changed: None,
        }
    }
    pub fn update(&mut self, ctx: &egui::Context) {
        const PAUSE: Duration = Duration::from_millis(800);
        if self.now == self.saved {
            self.changed = None;
            return;
        }
        let since = self.changed.get_or_insert_with(Instant::now).elapsed();
        if since < PAUSE {
            ctx.request_repaint_after(PAUSE - since);
        } else {
            self.write();
        }
    }
    pub fn write(&mut self) {
        if self.now != self.saved {
            // Without a place to write, the next start begins like the first.
            self.now.save().ok();
            self.saved = self.now.clone();
        }
        self.changed = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_opens_where_somebody_can_see_it() {
        let screen = (0, 1080);
        for (window, there) in [
            ((140, 940), (140, 800)),   // as it was closed
            ((-8, 1088), (-8, 1096)),   // over the whole screen, with the frame that does not show
            ((426, 1226), (280, 800)),  // partly below the screen
            ((2500, 3300), (280, 800)), // on a screen that is gone
            ((-1500, -700), (0, 800)),  // on one that was above
            ((100, 1500), (0, 1080)),   // from a larger screen
        ] {
            assert_eq!(within(window, screen), there, "{window:?}");
        }
        assert_eq!(within((2000, 2800), (1920, 3840)), (2000, 800));
    }

    #[test]
    fn a_reopened_copy_moves_to_the_front_once() {
        let copy = |name: &str| Copy {
            path: name.into(),
            title: name.into(),
            slug: Some(name.into()),
        };
        let mut settings = Settings::default();
        for name in ["a", "b", "a"] {
            settings.opened(copy(name));
        }
        assert_eq!(settings.copies, [copy("a"), copy("b")]);
        assert_eq!(settings.last, Some("a".into()));
        assert!(settings.copy_of("a").is_none(), "its folder is gone");
    }

    #[test]
    fn settings_of_another_version_still_load() {
        let read: Settings =
            serde_json::from_str(r#"{"last":"/p","window":{"zoom":1.5},"later":true}"#).unwrap();
        assert_eq!(
            (read.last, read.window.zoom),
            (Some("/p".into()), Some(1.5))
        );
    }
}
