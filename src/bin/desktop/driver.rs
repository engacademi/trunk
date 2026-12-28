//! Lets a test use the window as a person does: it finds things by the names that screen readers say, points at them,
//! types, and takes pictures. Only in builds for development.
//!
//! Orders come as lines on the standard input, and each is answered with one line. An order waits until it can be done:
//! `click NAME`, `wait NAME`, `gone NAME`, `type TEXT`, `key Ctrl+Enter`, `size 720 520`, `picture FILE`.
//! `NAME*` stands for every name that begins like this, and `*NAME*` for every one that has it somewhere.
//!
//! With `TRUNK_DRIVEN=watched` the pointer and the keyboard of the screen work as always. `where NAME` then says where
//! something is, for a film in which a real pointer goes there.
use super::app::App;
use eframe::egui::{
    self, accesskit, pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2, ViewportCommand,
};
use std::{
    collections::{BTreeSet, VecDeque},
    io::BufRead,
    sync::mpsc,
    time::{Duration, Instant},
};

/// Longer than anything in a test takes, and shorter than somebody waits for a test that hangs.
const PATIENCE: Duration = Duration::from_secs(40);

pub struct Driver {
    app: App,
    orders: mpsc::Receiver<String>,
    order: Option<(String, Instant)>,
    /// What the pointer and the keyboard do in the next frames, one step in each.
    steps: VecDeque<Vec<Event>>,
    picture: Option<String>,
    /// What an order that waits has seen so far. Notices go away, and one of them often says why it waits in vain.
    met: BTreeSet<String>,
    /// Somebody uses the window too.
    watched: bool,
}

struct Named {
    name: String,
    middle: Pos2,
    enabled: bool,
    /// Things in front of the page come before the page.
    front: bool,
}

impl Driver {
    pub fn around(app: App, ctx: &egui::Context, watched: bool) -> Self {
        ctx.enable_accesskit();
        let (send, orders) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
        });
        Self {
            app,
            orders,
            order: None,
            steps: VecDeque::new(),
            picture: None,
            met: BTreeSet::new(),
            watched,
        }
    }

    fn follow(&mut self, ctx: &egui::Context) {
        if !self.steps.is_empty() || self.picture.is_some() {
            return ctx.request_repaint();
        }
        if self.order.is_none() {
            self.order = self
                .orders
                .try_recv()
                .ok()
                .map(|order| (order, Instant::now()));
            self.met.clear();
        }
        let Some((order, since)) = &self.order else {
            return;
        };
        let (what, more) = order.split_once(' ').unwrap_or((order, ""));
        let find = || {
            let mut found: Vec<Named> = named(ctx)
                .into_iter()
                .filter(|n| n.enabled && fits(&n.name, more))
                .collect();
            found.sort_by_key(|n| (!n.front, n.middle.y as i32, n.middle.x as i32));
            found.into_iter().next()
        };
        let done = match what {
            "click" => find().is_some_and(|thing| {
                let button = |pressed| Event::PointerButton {
                    pos: thing.middle,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                // Down and up in one step: on a busy machine two would be far enough apart to be no click.
                self.steps.extend([
                    vec![Event::PointerMoved(thing.middle)],
                    vec![button(true), button(false)],
                    vec![],
                    vec![Event::PointerGone],
                ]);
                true
            }),
            "wait" => find().is_some(),
            "where" => match find() {
                Some(thing) => {
                    println!("{} {}", thing.middle.x, thing.middle.y);
                    self.order = None;
                    return;
                }
                None => false,
            },
            "gone" => find().is_none(),
            "type" => {
                self.steps.push_back(vec![Event::Text(more.to_owned())]);
                true
            }
            "key" => {
                let (key, modifiers) = key(more);
                let press = |pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                };
                self.steps.extend([vec![press(true)], vec![press(false)]]);
                true
            }
            "size" => {
                let sizes: Vec<f32> = more.split(' ').filter_map(|n| n.parse().ok()).collect();
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(sizes[0], sizes[1])));
                true
            }
            "picture" => {
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
                self.picture = Some(more.to_owned());
                false
            }
            other => panic!("There is no order {other}."),
        };
        if done {
            println!("ok");
            self.order = None;
        } else {
            let now: BTreeSet<String> = named(ctx)
                .into_iter()
                .map(|n| {
                    if n.enabled {
                        n.name
                    } else {
                        format!("({})", n.name)
                    }
                })
                .collect();
            if since.elapsed() > PATIENCE {
                let list = |names: Vec<&String>| {
                    names
                        .into_iter()
                        .map(|n| n.replace('\n', " / "))
                        .collect::<Vec<_>>()
                        .join(" | ")
                };
                println!(
                    "no: {} seconds. Came and went: {}. There is only: {}",
                    PATIENCE.as_secs(),
                    list(self.met.difference(&now).collect()),
                    list(now.iter().collect())
                );
                self.order = None;
            } else {
                self.met.extend(now);
            }
        }
        ctx.request_repaint_after(Duration::from_millis(30));
    }
}

impl eframe::App for Driver {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.update(ctx, frame);
        self.follow(ctx);
    }
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        // The pointer of the screen has nothing to say in a test, and neither has whoever moves the focus.
        if !self.watched {
            input
                .events
                .retain(|e| matches!(e, Event::Screenshot { .. }));
            input.focused = true;
        }
        for event in &input.events {
            let (Event::Screenshot { image, .. }, Some(path)) = (event, self.picture.take()) else {
                continue;
            };
            let bytes: Vec<u8> = image
                .pixels
                .iter()
                .flat_map(|p| [p.r(), p.g(), p.b()])
                .collect();
            let saved = image::save_buffer(
                &path,
                &bytes,
                image.size[0] as u32,
                image.size[1] as u32,
                image::ColorType::Rgb8,
            );
            println!(
                "{}",
                saved.map_or_else(|e| format!("no: {e}"), |()| "ok".into())
            );
            self.order = None;
        }
        input
            .events
            .extend(self.steps.pop_front().unwrap_or_default());
    }
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.app.on_exit(gl);
    }
}

fn fits(name: &str, wanted: &str) -> bool {
    match (wanted.strip_prefix('*'), wanted.strip_suffix('*')) {
        (Some(part), _) => name.contains(part.trim_end_matches('*')),
        (None, Some(start)) => name.starts_with(start),
        (None, None) => name == wanted,
    }
}

/// Everything in the window that has a name now, as screen readers are told.
fn named(ctx: &egui::Context) -> Vec<Named> {
    let window = ctx.screen_rect();
    let behind: std::collections::HashSet<egui::Id> = ctx.viewport(|view| {
        let layers = view.this_pass.widgets.layers();
        layers
            .filter(|(layer, _)| layer.order <= egui::Order::Middle)
            .flat_map(|(_, widgets)| widgets)
            .map(|w| w.id)
            .collect()
    });
    ctx.viewport(|view| {
        let nodes = view
            .this_pass
            .accesskit_state
            .iter()
            .flat_map(|state| &state.nodes);
        let named = nodes.filter_map(|(id, node)| {
            // The name of a thing, and what plain text says.
            let name = node.label().or(node
                .value()
                .filter(|_| node.role() == accesskit::Role::Label))?;
            // Of something that is partly scrolled away, only the rest can be clicked.
            let shown = match view.this_pass.widgets.get(*id) {
                Some(widget) => widget.interact_rect,
                None => {
                    let around = node.bounds()?;
                    egui::Rect::from_min_max(
                        pos2(around.x0 as f32, around.y0 as f32),
                        pos2(around.x1 as f32, around.y1 as f32),
                    )
                }
            };
            let middle = shown.center();
            (shown.is_positive() && window.contains(middle)).then(|| Named {
                name: name.to_owned(),
                middle,
                enabled: !node.is_disabled(),
                front: !behind.contains(id),
            })
        });
        named.collect()
    })
}

fn key(name: &str) -> (Key, Modifiers) {
    let mut modifiers = Modifiers::NONE;
    let mut key = None;
    for part in name.split('+') {
        match part {
            "Ctrl" => modifiers |= Modifiers::CTRL | Modifiers::COMMAND,
            "Shift" => modifiers |= Modifiers::SHIFT,
            other => key = Key::from_name(other),
        }
    }
    (
        key.unwrap_or_else(|| panic!("There is no key {name}.")),
        modifiers,
    )
}
