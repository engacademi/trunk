//! Who is signed in, and signing in: with the browser first, with a password when that does not work.
use super::{
    background::{Load, Operation, PATIENT},
    theme::{self, Icon, Tone},
};
use eframe::egui::{self, pos2, vec2, Color32, Rect, RichText, Stroke};
use std::sync::{Arc, Mutex};
use trunk::{account, Error, Kind, Session as Account, Task};
use zeroize::Zeroizing;

const REGISTER: &str = "https://www.engacademi.org/register";

/// What the website asks for while a sign-in waits for its approval.
#[derive(Clone)]
struct Code {
    code: String,
    page: String,
    direct_page: String,
    opened: bool,
}

#[derive(Default)]
pub struct Session {
    current: Option<Arc<Account>>,
    /// Reading the saved session. The credential store can take a moment, or ask the person to unlock it.
    restoring: Load<Result<Account, Error>>,
    started: bool,
    signing_in: Option<Operation<Account>>,
    code: Arc<Mutex<Option<Code>>>,
    leaving: Load<Result<bool, Error>>,
    problem: Option<String>,
    with_password: bool,
    username: String,
    password: Zeroizing<String>,
}

impl Session {
    pub fn account(&self) -> Option<Arc<Account>> {
        self.current.clone()
    }
    /// Whether it is still being found out who is signed in.
    pub fn is_restoring(&self) -> bool {
        !self.started || self.restoring.running()
    }

    /// Returns true when somebody has just signed in.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        if !self.started {
            self.started = true;
            self.restoring.start(ctx, Account::restore);
        }
        match self.restoring.answer() {
            Some(Ok(account)) => {
                self.current = Some(Arc::new(account));
                return true;
            }
            Some(Err(e)) if e.kind() != Kind::SignIn => self.problem = Some(in_window(&e)),
            _ => {}
        }
        self.leaving.take();
        let Some(answer) = self.signing_in.as_mut().and_then(Operation::answer) else {
            return false;
        };
        self.signing_in = None;
        *self.code.lock().unwrap() = None;
        match answer {
            Ok(account) => {
                self.current = Some(Arc::new(account));
                (self.problem, self.with_password) = (None, false);
                self.username.clear();
                true
            }
            Err(e) => {
                self.problem = (e.kind() != Kind::Cancelled).then(|| in_window(&e));
                false
            }
        }
    }

    /// The service does not accept this session any more. Local work goes on.
    pub fn ended(&mut self) {
        self.current = None;
    }

    pub fn sign_out(&mut self, ctx: &egui::Context) {
        self.current = None;
        self.problem = None;
        // Telling the service can take a moment, and forgetting it here never waits for that.
        self.leaving.start(ctx, || account::logout(&Task::quiet()));
    }

    fn with_browser(&mut self, ctx: &egui::Context) {
        self.problem = None;
        let code = self.code.clone();
        *code.lock().unwrap() = None;
        self.signing_in = Some(Operation::start(
            ctx,
            "Asking for a code",
            PATIENT,
            move |task| {
                let started = account::SignIn::start(task)?;
                *code.lock().unwrap() = Some(Code {
                    code: started.code.clone(),
                    page: started.page.clone(),
                    direct_page: started.direct_page.clone(),
                    opened: started.open_browser(),
                });
                started.wait(task)
            },
        ));
    }

    fn with_the_password(&mut self, ctx: &egui::Context) {
        self.problem = None;
        let (name, password) = (
            self.username.trim().to_owned(),
            std::mem::take(&mut self.password),
        );
        self.signing_in = Some(Operation::start(ctx, "Signing in", PATIENT, move |task| {
            account::login(&name, password, task)
        }));
    }

    /// The card that signs somebody in. `apart` is whether it stands alone on the screen.
    pub fn card(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::strong("Sign in to Eng Academi", 21.));
        ui.add_space(2.);
        if self.signing_in.is_some() {
            let code = self.code.lock().unwrap().clone();
            match code {
                Some(code) => self.waiting(ui, &code),
                None => {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(16.));
                        ui.label(theme::soft(if self.with_password {
                            "Signing in"
                        } else {
                            "Asking for a code"
                        }));
                    });
                    ui.add_space(4.);
                    if theme::button(ui, Tone::Plain, None, "Cancel").clicked() {
                        self.signing_in = None;
                    }
                }
            }
            return;
        }
        if let Some(problem) = &self.problem {
            super::notice::inline(ui, theme::Hue::Red, problem);
        }
        if self.with_password {
            self.password_form(ui);
        } else {
            ui.label("Your browser opens and asks you to approve this computer. Trunk never sees your password.");
            ui.add_space(6.);
            if theme::wide_button(
                ui,
                Tone::Primary,
                Some(Icon::Website),
                "Sign in with your browser",
            )
            .clicked()
            {
                self.with_browser(ui.ctx());
            }
            if theme::wide_button(ui, Tone::Plain, Some(Icon::Key), "Use a password instead")
                .clicked()
            {
                (self.with_password, self.problem) = (true, None);
            }
        }
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            ui.label(theme::soft("New here?"));
            ui.hyperlink_to(
                RichText::new("Create an account").font(theme::bold(12.5)),
                REGISTER,
            );
        });
    }

    fn waiting(&mut self, ui: &mut egui::Ui, code: &Code) {
        ui.label(if code.opened {
            "Your browser shows this code. Approve it there, and Trunk goes on by itself."
        } else {
            "Open this page on any device where you are signed in, and enter the code. Trunk goes on by itself."
        });
        ui.add_space(4.);
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 74.), egui::Sense::hover());
        ui.painter().rect(
            rect,
            12,
            theme::BAR,
            Stroke::new(1.0_f32, theme::BORDER),
            egui::StrokeKind::Inside,
        );
        let letters = ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            &code.code,
            egui::FontId::monospace(31.),
            theme::BRAND,
        );
        let spoken = ui.interact(letters, ui.id().with("code"), egui::Sense::hover());
        spoken.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("Code {}", code.code))
        });
        ui.add_space(2.);
        ui.horizontal_wrapped(|ui| {
            if theme::button(
                ui,
                Tone::Primary,
                Some(Icon::Open),
                if code.opened {
                    "Open the page again"
                } else {
                    "Open the page"
                },
            )
            .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&code.direct_page));
            }
            if theme::button(ui, Tone::Plain, Some(Icon::Copy), "Copy the code").clicked() {
                ui.ctx().copy_text(code.code.clone());
            }
            if theme::button(ui, Tone::Plain, None, "Cancel").clicked() {
                self.signing_in = None;
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.));
            ui.add(
                egui::Label::new(theme::soft(format!(
                    "Waiting for your approval on {}",
                    shorten(&code.page)
                )))
                .truncate(),
            );
        });
    }

    fn password_form(&mut self, ui: &mut egui::Ui) {
        let name = ui.label(theme::strong("Username", 13.)).id;
        ui.add(theme::field(&mut self.username, "").char_limit(256))
            .labelled_by(name);
        let word = ui.label(theme::strong("Password", 13.)).id;
        let shown = theme::field(&mut self.password, "")
            .password(true)
            .char_limit(16 * 1024)
            .show(ui);
        shown.response.clone().labelled_by(word);
        // The field would keep every earlier state of the password for undo.
        let mut state = shown.state;
        state.clear_undoer();
        state.store(ui.ctx(), shown.response.id);
        let entered = shown.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let complete = !self.password.is_empty() && !self.username.trim().is_empty();
        ui.add_space(4.);
        let go = ui
            .add_enabled_ui(complete, |ui| {
                theme::wide_button(ui, Tone::Primary, None, "Sign in").clicked()
            })
            .inner;
        if complete && (go || entered) {
            self.with_the_password(ui.ctx());
        }
        if theme::wide_button(
            ui,
            Tone::Plain,
            Some(Icon::Website),
            "Sign in with your browser",
        )
        .clicked()
        {
            (self.with_password, self.problem) = (false, None);
            self.password = Zeroizing::default();
            self.with_browser(ui.ctx());
        }
        ui.label(theme::soft(
            "If you use Google to sign in, use your browser.",
        ));
    }
}

fn shorten(page: &str) -> &str {
    page.trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.")
}

/// The picture on the first screen: two places, and what goes between them.
pub fn picture(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 170.), egui::Sense::hover());
    let paint = ui.painter();
    let box_size = vec2((rect.width() * 0.36).min(170.), 104.);
    let green = Color32::from_rgb(43, 122, 80);
    for (icon, name, x) in [
        (
            Icon::Computer,
            "This computer",
            rect.left() + box_size.x / 2.,
        ),
        (Icon::Cloud, "The cloud", rect.right() - box_size.x / 2.),
    ] {
        let part = Rect::from_center_size(pos2(x, rect.center().y), box_size);
        paint.rect(
            part,
            14,
            Color32::WHITE,
            Stroke::new(1.0_f32, theme::BORDER),
            egui::StrokeKind::Inside,
        );
        theme::icons::paint(
            paint,
            Rect::from_center_size(part.center() - vec2(0., 12.), vec2(44., 44.)),
            icon,
            green,
            2.,
        );
        paint.text(
            part.center() + vec2(0., 30.),
            egui::Align2::CENTER_CENTER,
            name,
            theme::bold(14.),
            theme::INK,
        );
    }
    let gap = (rect.left() + box_size.x + 12.)..=(rect.right() - box_size.x - 12.);
    for (up, word) in [(true, "push"), (false, "pull")] {
        let y = rect.center().y + if up { -16. } else { 18. };
        let (tail, tip) = if up {
            (*gap.start(), *gap.end())
        } else {
            (*gap.end(), *gap.start())
        };
        arrow(paint, pos2(tail, y), pos2(tip, y), green, 1.8);
        let above = y + if up { -11. } else { 12. };
        paint.text(
            pos2(rect.center().x, above),
            egui::Align2::CENTER_CENTER,
            word,
            theme::bold(13.),
            theme::SECONDARY,
        );
    }
}

/// A level arrow.
pub fn arrow(paint: &egui::Painter, tail: egui::Pos2, tip: egui::Pos2, color: Color32, width: f32) {
    let side = (tip.x - tail.x).signum();
    let stroke = Stroke::new(width, color);
    paint.line_segment([tail, tip - vec2(side, 0.)], stroke);
    paint.add(egui::Shape::line(
        vec![tip + vec2(-6. * side, -5.), tip, tip + vec2(-6. * side, 5.)],
        stroke,
    ));
}

/// The library speaks of commands. In the window, the buttons say what to do next, so those sentences go.
pub fn in_window(error: &Error) -> String {
    let text = error.message();
    let mut kept = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(". ").map_or(rest.len(), |at| at + 1);
        let (sentence, next) = rest.split_at(end);
        if !["trunk ", "--"]
            .iter()
            .any(|command| sentence.contains(command))
        {
            kept.push_str(sentence);
            kept.push(' ');
        }
        rest = next.trim_start();
    }
    if kept.trim().is_empty() {
        text.to_owned()
    } else {
        kept.trim_end().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_about_commands_stay_in_the_terminal() {
        let say = |text: &str| in_window(&Error::from(text));
        assert_eq!(
            say("You changed amp.cir and have not committed it, and the project has a newer version. Save yours with trunk commit -m TEXT, then run trunk pull again."),
            "You changed amp.cir and have not committed it, and the project has a newer version."
        );
        assert_eq!(
            say("Run trunk pull."),
            "Run trunk pull.",
            "something is better than nothing"
        );
        assert_eq!(
            say("This disk is full. Free some space and try again."),
            "This disk is full. Free some space and try again."
        );
    }
}
