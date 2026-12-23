use eframe::egui;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use trunk::{account, remote::SessionCredential};
use zeroize::{Zeroize, Zeroizing};

const RECHECK: Duration = Duration::from_secs(60);
type Verified = Result<Arc<SessionCredential>, String>;

pub struct Session {
    started: bool,
    pending: Option<mpsc::Receiver<Verified>>,
    current: Option<Arc<SessionCredential>>,
    check_at: Instant,
    error: Option<String>,
    username: String,
    secret: Zeroizing<String>,
    paste_token: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            started: false,
            pending: None,
            current: None,
            check_at: Instant::now(),
            error: None,
            username: String::new(),
            secret: Zeroizing::default(),
            paste_token: false,
        }
    }
}

impl Session {
    pub fn credential(&self) -> Option<Arc<SessionCredential>> {
        self.current.as_ref().filter(|c| c.is_valid()).cloned()
    }

    fn background(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce() -> Verified + Send + 'static,
    ) {
        let (sender, receiver) = mpsc::channel();
        self.pending = Some(receiver);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(work());
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        if self.current.as_ref().is_some_and(|c| !c.is_valid()) {
            self.current = None;
            self.pending = None;
            self.error = Some("Your session needs verification. Sign in again.".into());
        }
        if !self.started {
            self.started = true;
            self.background(ctx, || account::restore().map(Arc::new));
        }
        if let Some(receiver) = &self.pending {
            let result = match receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("Sign-in interrupted. Try again.".into())
                }
            };
            self.pending = None;
            match result {
                Ok(c) => {
                    self.current = Some(c);
                    self.error = None;
                    self.check_at = Instant::now() + RECHECK;
                }
                Err(reason) => {
                    if let Some(c) = self.current.take() {
                        c.invalidate();
                    }
                    self.error = if reason == "Sign in to Eng Academi with trunk auth login." {
                        None
                    } else {
                        Some(reason)
                    };
                }
            }
        }
        if let Some(c) = self.credential() {
            let remaining = self.check_at.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.background(ctx, move || {
                    c.validate()?;
                    Ok(c)
                });
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
    }

    pub fn sign_out(&mut self) {
        if let Some(c) = self.current.take() {
            c.invalidate();
        }
        self.pending = None;
        self.started = true;
        self.secret.zeroize();
        self.error = account::logout().err();
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, _api: &str) {
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Verifying account…");
            });
            return;
        }
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if !self.paste_token {
            ui.add(
                egui::TextEdit::singleline(&mut self.username)
                    .hint_text("Username")
                    .char_limit(256)
                    .margin(egui::Margin::symmetric(9, 7))
                    .desired_width(f32::INFINITY),
            );
        }
        let input = egui::TextEdit::singleline(&mut *self.secret)
            .password(true)
            .hint_text(if self.paste_token {
                "Access token"
            } else {
                "Password"
            })
            .char_limit(16 * 1024)
            .margin(egui::Margin::symmetric(9, 7))
            .desired_width(f32::INFINITY)
            .show(ui);
        let enter = input.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut state = input.state;
        state.clear_undoer();
        state.store(ui.ctx(), input.response.id);
        let enabled =
            !self.secret.is_empty() && (self.paste_token || !self.username.trim().is_empty());
        ui.add_space(2.);
        let submit = ui
            .horizontal(|ui| {
                let sign_in = ui
                    .add_enabled(enabled, super::theme::primary("Sign in"))
                    .clicked();
                if ui
                    .button("Sign up")
                    .on_hover_text("Create an Eng Academi account in your browser")
                    .clicked()
                {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(
                        "https://www.engacademi.org/register",
                    ));
                }
                sign_in
            })
            .inner;
        if enabled && (enter || submit) {
            self.error = None;
            let value = std::mem::take(&mut self.secret);
            let username = self.username.trim().to_owned();
            let pasted = self.paste_token;
            self.background(ui.ctx(), move || {
                if pasted {
                    account::login_token(value)
                } else {
                    account::login(&username, value)
                }
                .map(Arc::new)
            });
        }
        ui.separator();
        if ui
            .link(if self.paste_token {
                "Use a password"
            } else {
                "Use an access token"
            })
            .clicked()
        {
            self.paste_token = !self.paste_token;
            self.secret.zeroize();
        }
    }
}
