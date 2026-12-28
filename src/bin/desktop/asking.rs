//! Windows inside the window: a question before something cannot be taken back, and the list of keys.
use super::{
    desk::{Ask, Confirm, Desk},
    seen::State,
    sharing::Step,
    theme::{self, Icon, Tone},
    words,
};
use eframe::egui::{self, vec2, Color32, Key, Sense, Ui};

/// What a card in front of everything else wants. None while it stays open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Yes,
    No,
}

/// A card in the middle, with everything behind it dimmed. True when the person wants to leave it.
pub fn card(ctx: &egui::Context, id: &str, width: f32, content: impl FnOnce(&mut Ui)) -> bool {
    let room = ctx.screen_rect().size() - vec2(32., 32.);
    let frame = theme::panel()
        .inner_margin(egui::Margin::same(20))
        .corner_radius(14);
    let shown = egui::Modal::new(egui::Id::new(id))
        .frame(frame)
        .backdrop_color(Color32::from_rgba_unmultiplied(16, 40, 25, 92))
        .show(ctx, |ui| {
            ui.set_width(width.min(room.x - 40.));
            ui.set_max_height(room.y - 40.);
            content(ui);
        });
    shown.should_close()
}

/// One question with two buttons.
pub fn question(
    ctx: &egui::Context,
    title: &str,
    text: &str,
    yes: &str,
    tone: Tone,
) -> Option<Answer> {
    let mut answer = None;
    let left = card(ctx, "question", 420., |ui| {
        ui.spacing_mut().item_spacing.y = 8.;
        ui.add(egui::Label::new(theme::strong(title, 17.)).wrap());
        ui.add(egui::Label::new(egui::RichText::new(text).color(theme::INK)).wrap());
        ui.add_space(8.);
        let row = vec2(ui.available_width(), 34.);
        ui.allocate_ui_with_layout(
            row,
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                if theme::button(ui, tone, None, yes).clicked()
                    || tone != Tone::Danger && ui.input(|i| i.key_pressed(Key::Enter))
                {
                    answer = Some(Answer::Yes);
                }
                if theme::button(ui, Tone::Plain, None, "Cancel").clicked() {
                    answer = Some(Answer::No);
                }
            },
        );
    });
    answer.or(left.then_some(Answer::No))
}

impl Desk {
    pub fn questions(&mut self, ctx: &egui::Context) {
        let Some(confirm) = &self.confirm else { return };
        let name = |path: &std::path::Path| words::split(path).0;
        let (title, text, yes, tone) = match confirm {
            Confirm::Discard(paths) => {
                let what = if let [one] = paths.as_slice() { name(one) } else { words::count(paths.len(), "file") };
                // A file that no commit has yet goes away altogether.
                let new = self.seen.as_ref().is_some_and(|seen| seen.files.iter().any(|f| paths.contains(&f.path) && f.uncommitted && f.here == State::New));
                if new {
                    (format!("Delete {what}?"), "No commit has it yet, so it cannot be brought back.".to_owned(), "Delete", Tone::Danger)
                } else {
                    (format!("Discard your changes in {what}?"), "The file goes back to your last commit. What you changed since then is gone and cannot be brought back.".to_owned(), "Discard", Tone::Danger)
                }
            }
            Confirm::Restore(_, path) => (
                format!("Replace {}?", name(path)),
                "It has changes that are not committed. They would be gone. Commit them first if you want to keep them.".to_owned(),
                "Replace it",
                Tone::Danger,
            ),
            Confirm::DeleteBranch(branch) => (
                format!("Delete {} from this computer?", words::clean(branch)),
                "Nothing is lost: Trunk only deletes a branch whose commits are also in the cloud or on the branch that you are on.".to_owned(),
                "Delete",
                Tone::Danger,
            ),
            Confirm::CommitFirst(step) => {
                let (goal, yes) = match step {
                    Step::Merge(branch) => (format!("merges {}", words::clean(branch.strip_prefix("trunk/").unwrap_or(branch))), "Commit and merge"),
                    Step::Switch(branch) => (format!("switches to {}", words::clean(branch)), "Commit and switch"),
                };
                let here = self.seen.as_ref().and_then(|s| s.branch.as_deref()).map_or("this branch".into(), words::clean);
                // There is at least one, also when the window has not seen it yet.
                let files = words::count(self.seen.as_ref().map_or(1, |seen| seen.uncommitted().count().max(1)), "file");
                (format!("Commit {files} first?"), format!("You changed {files} on {here}. Trunk commits that, so that nothing is lost, and then {goal}."), yes, Tone::Primary)
            }
        };
        match question(ctx, &title, &text, yes, tone) {
            None => return,
            Some(Answer::No) => {
                self.confirm = None;
                return;
            }
            Some(Answer::Yes) => {}
        }
        match self.confirm.take() {
            Some(Confirm::Discard(paths)) => self.ask(Ask::Discard(paths)),
            Some(Confirm::Restore(revision, path)) => self.ask(Ask::Restore(revision, path)),
            Some(Confirm::DeleteBranch(branch)) => self.ask(Ask::DeleteBranch(branch)),
            Some(Confirm::CommitFirst(step)) => self.ask(Ask::CommitAndChange(step)),
            None => {}
        }
    }
}

const KEYS: [(&str, &str); 11] = [
    ("Ctrl + Enter", "The green button: commit, pull and push"),
    ("F5  or  Ctrl + R", "Look at the cloud now"),
    ("Ctrl + 1, 2, 3", "Here and cloud, History, Branches"),
    ("Up and Down", "The next file or commit"),
    ("Esc", "Back, or close what is open"),
    ("Ctrl + P", "Your projects"),
    ("Ctrl + O", "Open a folder"),
    ("Ctrl + Plus, Minus, 0", "Larger, smaller, normal size"),
    ("Drag, wheel", "Turn or move a drawing, and zoom"),
    ("Double click", "All of a drawing again"),
    ("?", "This list"),
];

/// Every key, as people name it on their own keyboard.
pub fn keys(ctx: &egui::Context, open: &mut bool) {
    let mut close = false;
    let left = card(ctx, "keys", 470., |ui| {
        ui.horizontal(|ui| {
            ui.label(theme::strong("Keyboard", 17.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = theme::quiet_icon(ui, Icon::Close, "Close").clicked()
            });
        });
        ui.add_space(6.);
        egui::ScrollArea::vertical()
            .max_height(ui.ctx().screen_rect().height() - 150.)
            .show(ui, |ui| {
                for (keys, what) in KEYS {
                    let keys = if cfg!(target_os = "macos") {
                        keys.replace("Ctrl", "\u{2318}")
                    } else {
                        keys.to_owned()
                    };
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::hover());
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Label,
                            true,
                            format!("{keys}: {what}"),
                        )
                    });
                    theme::line(
                        ui,
                        rect.left_center(),
                        170.,
                        &keys,
                        theme::bold(13.5),
                        theme::INK,
                    );
                    theme::line(
                        ui,
                        rect.left_center() + vec2(180., 0.),
                        rect.width() - 180.,
                        what,
                        theme::plain(13.5),
                        theme::SECONDARY,
                    );
                    ui.painter().hline(
                        rect.x_range(),
                        rect.bottom(),
                        egui::Stroke::new(1.0_f32, theme::LINE),
                    );
                }
            });
    });
    if left || close {
        *open = false;
    }
}
