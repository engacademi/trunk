//! Trunk's desktop app: a project on this computer beside the same project in the cloud.
#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

#[path = "desktop/app.rs"]
mod app;
#[path = "desktop/asking.rs"]
mod asking;
#[path = "desktop/background.rs"]
mod background;
#[path = "desktop/branches.rs"]
mod branches;
#[path = "desktop/compare.rs"]
mod compare;
#[path = "desktop/connecting.rs"]
mod connecting;
#[path = "desktop/desk.rs"]
mod desk;
#[cfg(feature = "development-api")]
#[path = "desktop/driver.rs"]
mod driver;
#[path = "desktop/file_types.rs"]
mod file_types;
#[path = "desktop/history.rs"]
mod history;
#[path = "desktop/home.rs"]
mod home;
#[path = "desktop/notice.rs"]
mod notice;
#[cfg(windows)]
#[path = "desktop/on_windows.rs"]
mod on_windows;
#[path = "desktop/open.rs"]
mod open;
#[path = "desktop/pick.rs"]
mod pick;
#[path = "desktop/plan.rs"]
mod plan;
#[path = "desktop/projects.rs"]
mod projects;
#[path = "desktop/sayings.rs"]
mod sayings;
#[path = "desktop/seen.rs"]
mod seen;
#[path = "desktop/session.rs"]
mod session;
#[path = "desktop/settings.rs"]
mod settings;
#[path = "desktop/sharing.rs"]
mod sharing;
#[path = "desktop/theme.rs"]
mod theme;
#[path = "desktop/versions.rs"]
mod versions;
#[path = "desktop/watch.rs"]
mod watch;
#[path = "desktop/words.rs"]
mod words;

use eframe::egui;

const SMALLEST: [f32; 2] = [720., 520.];

fn main() -> eframe::Result<()> {
    trunk::introduce("trunk-desktop");
    let folder = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    eframe::run_native(
        "Trunk",
        window(&settings::Settings::load().window),
        Box::new(move |cc| {
            #[cfg_attr(not(windows), allow(unused_mut))]
            let mut app = app::App::new(&cc.egui_ctx, folder);
            #[cfg(windows)]
            {
                app.frame = on_windows::Frame::new(cc);
            }
            #[cfg(feature = "development-api")]
            if let Some(how) = std::env::var_os("TRUNK_DRIVEN") {
                let watched = how == "watched";
                return Ok(Box::new(driver::Driver::around(app, &cc.egui_ctx, watched)));
            }
            Ok(Box::new(app))
        }),
    )
}

/// The window as it was when it was closed last. The system draws its frame, so it moves, snaps and scales like others.
fn window(last: &settings::Window) -> eframe::NativeOptions {
    let [width, height] = last.size.unwrap_or([1240., 760.]);
    let mut view = egui::ViewportBuilder::default()
        .with_app_id("trunk")
        .with_icon(theme::window_icon())
        .with_inner_size([width.max(SMALLEST[0]), height.max(SMALLEST[1])])
        .with_min_inner_size(SMALLEST)
        .with_maximized(last.maximized);
    if let Some([left, top]) = last.place {
        view = view.with_position([left, top]);
    }
    eframe::NativeOptions {
        viewport: view,
        centered: last.place.is_none(),
        ..Default::default()
    }
}
