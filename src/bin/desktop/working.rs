use super::{theme, Desktop, Update};
use eframe::egui;
use std::{ffi::OsString, path::Path};

pub(super) struct File {
    path: OsString,
    staged: bool,
    unstaged: bool,
    untracked: bool,
}

pub(super) fn files(root: &Path) -> Result<Vec<File>, String> {
    let result = trunk::local::git_command(root)
        .args([
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=all",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).into());
    }
    result
        .stdout
        .split(|&b| b == 0)
        .filter(|r| !r.is_empty())
        .map(|record| {
            if record.len() < 4 || record[2] != b' ' {
                return Err("Git returned an unreadable change entry.".into());
            }
            let value = &record[3..];
            #[cfg(unix)]
            let path = {
                use std::os::unix::ffi::OsStringExt;
                OsString::from_vec(value.to_vec())
            };
            #[cfg(not(unix))]
            let path = OsString::from(
                std::str::from_utf8(value).map_err(|_| "Could not read the changed filename.")?,
            );
            Ok(File {
                path,
                staged: !matches!(record[0], b' ' | b'?'),
                unstaged: record[1] != b' ',
                untracked: record[0] == b'?',
            })
        })
        .collect()
}

impl Desktop {
    pub(super) fn inspect(&mut self, mut args: Vec<OsString>) {
        let Some(auth) = self.session.credential() else {
            return;
        };
        self.page = super::Page::Worktree;
        self.inspect_text.clear();
        self.history_list = args.first().is_some_and(|item| item == "log");
        self.inspected_commit = match args.as_slice() {
            [cmd, id] if cmd == "show" => id.to_str().map(str::to_owned),
            _ => None,
        };
        if self.history_list {
            args.push("--full-id".into());
        }
        self.spawn(move |path| {
            trunk::execute_with_session(&path, &args, Some(&auth)).map(Update::Inspection)
        });
    }

    pub(super) fn worktree(&mut self, ui: &mut egui::Ui) {
        ui.heading("Changes & history");
        let mut action = None;
        let mut inspect = None;
        let staged_count = self.status.iter().filter(|f| f.staged).count();
        let staged = staged_count > 0;
        theme::glass().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong("Working copy");
                ui.label(
                    egui::RichText::new(format!(
                        "{} changed  ·  {staged_count} staged",
                        self.status.len()
                    ))
                    .color(theme::SECONDARY),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.message)
                        .hint_text("Commit message")
                        .desired_width(240.),
                );
                let label = if staged {
                    "Commit staged"
                } else {
                    "Commit all changes"
                };
                if ui
                    .add_enabled(
                        !self.status.is_empty() && !self.message.trim().is_empty(),
                        theme::primary(label),
                    )
                    .clicked()
                {
                    let mut args = vec!["commit".into()];
                    if staged {
                        args.push("--staged".into());
                    }
                    args.extend(["-m".into(), self.message.clone().into()]);
                    action = Some(args);
                }
                if theme::icon_button(ui, theme::Icon::Refresh, "Refresh changes").clicked() {
                    self.refresh();
                }
                if ui.button("History").clicked() {
                    inspect = Some(vec!["log".into()]);
                }
                ui.menu_button("More", |ui| {
                    for (label, args) in [
                        ("Working diff", vec!["diff"]),
                        ("Staged diff", vec!["diff", "--staged"]),
                        ("List shelves", vec!["stash", "list"]),
                        ("Recent branch tips", vec!["reflog"]),
                        ("Verify repository", vec!["fsck"]),
                    ] {
                        if ui.button(label).clicked() {
                            inspect = Some(args.into_iter().map(OsString::from).collect());
                            ui.close_menu();
                        }
                    }
                    ui.separator();
                    if ui
                        .add_enabled(!self.status.is_empty(), egui::Button::new("Shelve changes"))
                        .clicked()
                    {
                        let description = if self.message.trim().is_empty() {
                            "Working changes"
                        } else {
                            self.message.trim()
                        };
                        action = Some(vec![
                            "stash".into(),
                            "push".into(),
                            "-m".into(),
                            description.into(),
                        ]);
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            self.status.is_empty(),
                            egui::Button::new("Restore latest shelf"),
                        )
                        .clicked()
                    {
                        action = Some(vec!["stash".into(), "pop".into()]);
                        ui.close_menu();
                    }
                });
            });
            if self.status.is_empty() {
                ui.weak("Working copy is clean");
            }
            egui::ScrollArea::vertical()
                .id_salt("work-files")
                .max_height(240.)
                .show(ui, |ui| {
                    for file in self.status.iter().take(500) {
                        ui.separator();
                        ui.push_id(&file.path, |ui| {
                            ui.horizontal(|ui| {
                                let name = file.path.to_string_lossy();
                                let width = (ui.available_width() - 245.).max(70.);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(width, 33.),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.add(egui::Label::new(name.as_ref()).truncate())
                                            .on_hover_text(name.as_ref());
                                    },
                                );
                                if file.staged && ui.small_button("Unstage").clicked() {
                                    action = Some(vec![
                                        "restore".into(),
                                        "--staged".into(),
                                        "--".into(),
                                        file.path.clone(),
                                    ]);
                                }
                                if file.unstaged && ui.small_button("Stage").clicked() {
                                    action =
                                        Some(vec!["add".into(), "--".into(), file.path.clone()]);
                                }
                                if file.unstaged
                                    && !file.untracked
                                    && ui.small_button("Discard…").clicked()
                                {
                                    self.discard_path = Some(file.path.clone());
                                }
                            })
                        });
                    }
                    if self.status.len() > 500 {
                        ui.label(format!(
                            "Showing 500 of {} changed files",
                            self.status.len()
                        ));
                    }
                });
            if let Some(path) = self.discard_path.clone() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "Discard unstaged edits to {}?",
                        path.to_string_lossy()
                    ));
                    if ui.button("Discard edits").clicked() {
                        action = Some(vec![
                            "restore".into(),
                            "--worktree".into(),
                            "--".into(),
                            path,
                        ]);
                        self.discard_path = None;
                    }
                    if ui.button("Cancel").clicked() {
                        self.discard_path = None;
                    }
                });
            }
        });
        if !self.inspect_text.is_empty() {
            theme::glass().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.strong(if self.history_list {
                        "Revision history"
                    } else {
                        "Inspection"
                    });
                    if let Some(id) = &self.inspected_commit {
                        if ui.small_button("Export ZIP…").clicked() {
                            if let Some(file) = rfd::FileDialog::new()
                                .set_file_name(format!("revision-{}.zip", &id[..8]))
                                .save_file()
                            {
                                action = Some(vec![
                                    "archive".into(),
                                    id.into(),
                                    "--output".into(),
                                    file.into_os_string(),
                                ]);
                            }
                        }
                        if ui.small_button("Back to history").clicked() {
                            inspect = Some(vec!["log".into()]);
                        }
                    }
                    if theme::icon_button(ui, theme::Icon::Close, "Close inspection").clicked() {
                        self.inspect_text.clear();
                    }
                });
                egui::ScrollArea::both()
                    .id_salt("inspection-output")
                    .max_height(320.)
                    .show(ui, |ui| {
                        if self.history_list {
                            for line in self.inspect_text.lines() {
                                if let Some((id, title)) = line.split_once(' ').filter(|(id, _)| {
                                    matches!(id.len(), 40 | 64)
                                        && id.bytes().all(|b| b.is_ascii_hexdigit())
                                }) {
                                    if ui
                                        .selectable_label(false, format!("{}   {title}", &id[..8]))
                                        .clicked()
                                    {
                                        inspect = Some(vec!["show".into(), id.into()]);
                                    }
                                } else {
                                    ui.label(line);
                                }
                            }
                        } else {
                            ui.monospace(&self.inspect_text);
                        }
                    });
            });
        }
        if let Some(args) = action {
            self.inspect_text.clear();
            self.command(args);
        } else if let Some(args) = inspect {
            self.inspect(args);
        }
    }
}
