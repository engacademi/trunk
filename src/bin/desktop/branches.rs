//! Visual branch cards. Git edges represent retained commit ancestry. Website edges use recorded sources.
use super::{branch_label, preview::Branch, theme, Desktop, Page, Update};
use eframe::egui::{self, Color32, RichText};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

pub(super) struct Node {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub parents: Vec<String>,
    pub current: bool,
}

pub(super) struct Map {
    nodes: Vec<Node>,
    query: String,
    grid: Vec<(usize, usize)>,
    row_sizes: Vec<usize>,
    links: Vec<(usize, usize)>,
}

impl Map {
    pub fn new(nodes: Vec<Node>) -> Self {
        let by_id: HashMap<_, _> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        let mut links = Vec::new();
        let mut children = vec![Vec::new(); nodes.len()];
        let mut needed = vec![0usize; nodes.len()];
        for (child, node) in nodes.iter().enumerate() {
            for parent in &node.parents {
                if let Some(&from) = by_id.get(parent.as_str()) {
                    links.push((from, child));
                    children[from].push(child);
                    needed[child] += 1;
                }
            }
        }
        let mut queue: VecDeque<_> = (0..nodes.len()).filter(|&i| needed[i] == 0).collect();
        let mut levels = vec![0; nodes.len()];
        while let Some(from) = queue.pop_front() {
            for &to in &children[from] {
                levels[to] = levels[to].max(levels[from] + 1);
                needed[to] -= 1;
                if needed[to] == 0 {
                    queue.push_back(to);
                }
            }
        }
        let mut row_sizes = vec![0; levels.iter().max().copied().unwrap_or(0) + 1];
        let grid = levels
            .into_iter()
            .map(|row| {
                let column = row_sizes[row];
                row_sizes[row] += 1;
                (column, row)
            })
            .collect();
        Self {
            nodes,
            query: String::new(),
            grid,
            row_sizes,
            links,
        }
    }

    pub fn matches_selection(&self, id: &str) -> bool {
        let needle = self.query.trim().to_lowercase();
        needle.is_empty()
            || self
                .nodes
                .iter()
                .any(|node| node.id == id && node.label.to_lowercase().contains(&needle))
    }

    pub fn show(&mut self, ui: &mut egui::Ui, selected: &mut Option<String>, height: f32) {
        theme::search_field(
            ui,
            &mut self.query,
            "Find a branch",
            ui.available_width().min(310.),
        );
        if self.nodes.is_empty() {
            ui.label("No branches yet.");
            return;
        }
        let needle = self.query.trim().to_lowercase();
        if !needle.is_empty() {
            egui::ScrollArea::vertical()
                .id_salt("matching-branches")
                .max_height(height)
                .show(ui, |ui| {
                    let mut found = false;
                    for node in &self.nodes {
                        if node.label.to_lowercase().contains(&needle) {
                            found = true;
                            if ui
                                .selectable_label(
                                    selected.as_ref() == Some(&node.id),
                                    format!("{}    {}", node.label, node.detail),
                                )
                                .clicked()
                            {
                                *selected = Some(node.id.clone());
                            }
                        }
                    }
                    if !found {
                        ui.label("No matching branches.");
                    }
                });
            return;
        }

        let card = egui::vec2((ui.available_width() - 30.).clamp(138., 205.), 65.);
        let gap = egui::vec2(24., 34.);
        let width = self.row_sizes.iter().max().copied().unwrap_or(1) as f32 * (card.x + gap.x)
            - gap.x
            + 22.;
        let total = egui::vec2(
            width.max(ui.available_width() - 12.),
            self.row_sizes.len() as f32 * (card.y + gap.y) - gap.y + 22.,
        );
        let parent_clip = ui.clip_rect();
        egui::ScrollArea::both()
            .id_salt("branch-map")
            .auto_shrink([false, true])
            .max_height(height)
            .show(ui, |ui| {
                let (_, bounds) = ui.allocate_space(total);
                let rect = |i: usize| {
                    let (col, row) = self.grid[i];
                    let row_width = self.row_sizes[row] as f32 * (card.x + gap.x) - gap.x;
                    let x = bounds.center().x - row_width * 0.5 + col as f32 * (card.x + gap.x);
                    let y = bounds.top() + 11. + row as f32 * (card.y + gap.y);
                    egui::Rect::from_min_size(egui::pos2(x, y), card)
                };
                let stroke = egui::Stroke::new(1.5_f32, Color32::from_rgb(104, 139, 118));
                for &(from, to) in &self.links {
                    let a = rect(from).center_bottom();
                    let b = rect(to).center_top();
                    if !ui.is_rect_visible(egui::Rect::from_two_pos(a, b).expand(3.)) {
                        continue;
                    }
                    let mid = (a.y + b.y) / 2.;
                    ui.painter()
                        .add(egui::epaint::CubicBezierShape::from_points_stroke(
                            [a, egui::pos2(a.x, mid), egui::pos2(b.x, mid), b],
                            false,
                            Color32::TRANSPARENT,
                            stroke,
                        ));
                    ui.painter()
                        .line_segment([b - egui::vec2(3., 5.), b], stroke);
                    ui.painter()
                        .line_segment([b + egui::vec2(3., -5.), b], stroke);
                }
                for (i, node) in self.nodes.iter().enumerate() {
                    let r = rect(i);
                    if !parent_clip.intersects(r) || !ui.is_rect_visible(r) {
                        continue;
                    }
                    let response =
                        ui.interact(r, ui.make_persistent_id(&node.id), egui::Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            ui.is_enabled(),
                            &node.label,
                        )
                    });
                    let chosen = selected.as_ref() == Some(&node.id);
                    let fill = if chosen || response.has_focus() {
                        Color32::from_rgb(226, 241, 226)
                    } else if response.hovered() {
                        Color32::from_rgb(240, 247, 237)
                    } else {
                        Color32::from_rgb(251, 253, 249)
                    };
                    let edge = if chosen || response.has_focus() || node.current {
                        Color32::from_rgb(48, 111, 77)
                    } else {
                        Color32::from_rgb(167, 192, 169)
                    };
                    ui.painter().rect(
                        r,
                        9,
                        fill,
                        egui::Stroke::new(if chosen { 2.0_f32 } else { 1.0_f32 }, edge),
                        egui::StrokeKind::Inside,
                    );
                    if node.current {
                        let a = r.left_top() + egui::vec2(2., 12.);
                        ui.painter().line_segment(
                            [a, egui::pos2(a.x, r.bottom() - 12.)],
                            egui::Stroke::new(3.0_f32, Color32::from_rgb(33, 113, 73)),
                        );
                    }
                    let mark = r.left_center() + egui::vec2(18., 0.);
                    let painter = ui.painter_at(r.shrink(4.));
                    painter.line_segment(
                        [mark - egui::vec2(3., 8.), mark + egui::vec2(-3., 8.)],
                        stroke,
                    );
                    painter.line_segment(
                        [mark - egui::vec2(3., 0.), mark + egui::vec2(5., -6.)],
                        stroke,
                    );
                    for offset in [(-3., -8.), (-3., 8.), (5., -6.)] {
                        painter.circle_filled(mark + egui::vec2(offset.0, offset.1), 2.8, edge);
                    }
                    for (label, y, size, color) in [
                        (&node.label, -9., 16., Color32::from_rgb(24, 58, 36)),
                        (&node.detail, 11., 12.5, theme::SECONDARY),
                    ] {
                        let galley =
                            egui::WidgetText::from(RichText::new(label).size(size).color(color))
                                .into_galley(
                                    ui,
                                    Some(egui::TextWrapMode::Truncate),
                                    r.width() - 44.,
                                    egui::TextStyle::Body,
                                );
                        let pos =
                            egui::pos2(r.left() + 36., r.center().y + y - galley.size().y / 2.);
                        painter
                            .with_clip_rect(r.shrink(7.).intersect(ui.clip_rect()))
                            .galley(pos, galley, color);
                    }
                    if response.clicked() {
                        *selected = Some(node.id.clone());
                    }
                    response.on_hover_text(format!("{}\n{}", node.label, node.detail));
                }
            });
    }
}

pub(super) struct LocalMap {
    map: Map,
    limited: bool,
}
impl LocalMap {
    pub fn initial_selection(&self, previous: Option<&String>) -> Option<String> {
        previous
            .filter(|id| self.map.nodes.iter().any(|n| &n.id == *id))
            .cloned()
            .or_else(|| {
                self.map
                    .nodes
                    .iter()
                    .find(|node| node.current)
                    .map(|n| n.id.clone())
            })
    }
}
const COMMITS: usize = 4096;
fn commit_id(id: &str) -> String {
    format!("commit:{id}")
}
fn ref_id(name: &str) -> String {
    format!("ref:{name}")
}

pub(super) fn local(root: &Path, refs: &[Branch]) -> Result<LocalMap, String> {
    let limit = format!("--max-count={}", COMMITS + 1);
    let raw = super::preview::read_git(
        root,
        &[
            "rev-list",
            "--topo-order",
            "--parents",
            &limit,
            "--branches",
            "--remotes=trunk",
        ],
        4 * 1024 * 1024,
    )?;
    let data = std::str::from_utf8(&raw).map_err(|_| "Invalid Git ancestry.")?;
    Ok(build_local(refs, data))
}

fn build_local(refs: &[Branch], data: &str) -> LocalMap {
    let mut tips: HashMap<&str, Vec<&Branch>> = HashMap::new();
    for b in refs {
        tips.entry(&b.id).or_default().push(b);
    }
    let mut commits = Vec::new();
    let mut children: HashMap<&str, usize> = HashMap::new();
    for line in data.lines().take(COMMITS) {
        let mut items = line.split_ascii_whitespace();
        if let Some(id) = items.next() {
            let parents: Vec<_> = items.collect();
            for &parent in &parents {
                *children.entry(parent).or_default() += 1;
            }
            commits.push((id, parents));
        }
    }
    let included: HashSet<_> = commits.iter().map(|c| c.0).collect();
    let mut limited = data.lines().nth(COMMITS).is_some();
    let mut anchors = HashMap::<&str, String>::new();
    let mut nodes = Vec::new();
    let branch_node = |b: &Branch, parents| Node {
        id: ref_id(&b.name),
        label: branch_label(&b.name).to_owned(),
        detail: format!(
            "{}  ·  {}",
            if b.current {
                "Current"
            } else if b.remote {
                "Fetched"
            } else {
                "Local"
            },
            &b.id[..8]
        ),
        parents,
        current: b.current,
    };
    for (id, parents) in commits.into_iter().rev() {
        let known: Vec<String> = parents
            .iter()
            .filter_map(|p| anchors.get(p).cloned())
            .collect();
        let names = tips.get(id);
        if names.is_none() && known.len() == 1 && parents.len() == 1 && children.get(id) == Some(&1)
        {
            anchors.insert(id, known[0].clone());
            continue;
        }
        let boundary = parents.iter().any(|p| !included.contains(p));
        limited |= boundary;
        if let Some([b]) = names.map(Vec::as_slice) {
            anchors.insert(id, ref_id(&b.name));
            nodes.push(branch_node(b, known));
        } else {
            let key = commit_id(id);
            anchors.insert(id, key.clone());
            let detail = if boundary {
                "History boundary"
            } else if parents.len() > 1 {
                "Merge commit"
            } else if names.is_some() {
                "Shared tip"
            } else if children.get(id).is_some_and(|&n| n > 1) {
                "Fork commit"
            } else {
                "Root commit"
            };
            nodes.push(Node {
                id: key.clone(),
                label: id[..8].into(),
                detail: detail.into(),
                parents: known,
                current: false,
            });
            for b in names.into_iter().flatten() {
                nodes.push(branch_node(b, vec![key.clone()]));
            }
        }
    }
    for b in refs.iter().filter(|b| !included.contains(b.id.as_str())) {
        limited = true;
        nodes.push(branch_node(b, Vec::new()));
    }
    LocalMap {
        map: Map::new(nodes),
        limited,
    }
}

impl Desktop {
    pub(super) fn show_branches(&mut self) {
        self.page = Page::Branches;
        if self.branch_map.is_none() && !self.site_branch_tab {
            self.load_branch_map();
        }
    }
    pub(super) fn load_branch_map(&mut self) {
        let refs = self.refs.clone();
        self.spawn(move |root| local(&root, &refs).map(Update::BranchMap));
    }
    pub(super) fn branch_page(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::display("Branches", 30.).strong());
        if let Some(slug) = self.linked.clone() {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(!self.site_branch_tab, "Working copy")
                    .clicked()
                {
                    self.site_branch_tab = false;
                    self.show_branches();
                }
                if ui
                    .selectable_label(self.site_branch_tab, "Website simulations")
                    .clicked()
                {
                    self.site_branch_tab = true;
                }
            });
            if self.site_branch_tab {
                if let Some(account) = self.session.credential() {
                    self.website_branches.show(ui, account, &slug);
                }
                return;
            }
        }
        let mut compare = None;
        let mut checkout = None;
        theme::glass().show(ui,|ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("Working copy  ·  {} {}",self.refs.len(),if self.refs.len() == 1 {"branch"}else{"branches"}));
                if theme::icon_button(ui,theme::Icon::Refresh,"Refresh branches").clicked(){ self.refresh(); }
                if self.linked.is_some() && ui.button("Fetch branches").clicked(){self.run(&["fetch"]);}
            });
            ui.separator();
            let Some(local)=&mut self.branch_map else{
                if self.job.is_some(){ui.spinner();}else if ui.button("Reload branch map").clicked(){self.load_branch_map();}
                return;
            };
            let height=(ui.available_height()-125.).clamp(120.,610.);
            local.map.show(ui,&mut self.branch_selection,height);
            if local.limited {ui.label("Ancestry is limited to the most recent 4,096 commits. All branch tips are shown.");}
            if let Some(id)=self.branch_selection.as_ref().filter(|id|local.map.matches_selection(id)) {
                if let Some(node)=local.map.nodes.iter().find(|n| &n.id==id){
                    ui.separator();
                    ui.horizontal_wrapped(|ui|{
                        ui.label(RichText::new(&node.label).strong());
                        if let Some(name)=id.strip_prefix("ref:") {
                            if !node.current && ui.button("Compare with current").clicked() {
                                compare = Some(name.to_owned());
                            }
                            let local_branch = self.refs.iter().any(|r| r.name == name && !r.remote && !r.current);
                            if local_branch && ui.button("Switch branch").clicked() {
                                checkout = Some(name.to_owned());
                            }
                        } else {ui.label(&node.detail);}
                    });
                }
            }
        });
        if let Some(name) = compare {
            self.source = name;
            self.page = Page::Compare;
            self.begin_compare();
        } else if let Some(name) = checkout {
            self.command(vec!["switch".into(), name.into()]);
        }
    }
}

#[cfg(test)]
#[path = "../../../validation/branch_checks.rs"]
mod checks;
