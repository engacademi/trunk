//! Text line by line: two versions beside each other with what changed marked, or one version alone.
use super::theme::{self, Version};
use egui::{self, pos2, vec2, Color32, FontId, Rect, Sense, Ui};
use similar::{ChangeTag, TextDiff};

/// Longer files are cut off, and say so. A diff of more lines than this helps nobody.
const LINES: usize = 20_000;
/// Equal lines that stay visible around a change.
const CONTEXT: usize = 3;
const ROW: f32 = 19.;

type Line = (usize, String);

#[derive(Debug, PartialEq)]
enum Row {
    Same(Line, Line),
    /// A line that changed, or that only one side has.
    Differs(Option<Line>, Option<Line>),
    /// Lines that are the same on both sides and are not shown until somebody asks.
    Folded(Vec<(Line, Line)>),
}

pub struct Comparison {
    rows: Vec<Row>,
    alone: Option<Vec<Line>>,
    changes: usize,
    cut: bool,
    /// How far long lines are moved to the left, on both sides.
    shift: f32,
    longest: usize,
}

/// Whether these bytes are text that can be shown as such.
pub fn read(bytes: &[u8]) -> Option<&str> {
    (!bytes.contains(&0))
        .then(|| std::str::from_utf8(bytes).ok())
        .flatten()
}

fn clean(line: &str) -> String {
    let line = line.trim_end_matches(['\n', '\r']).replace('\t', "    ");
    line.chars()
        .take(2_000)
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect()
}

impl Comparison {
    pub fn alone(text: &str) -> Self {
        let lines: Vec<Line> = text
            .lines()
            .take(LINES)
            .enumerate()
            .map(|(n, line)| (n + 1, clean(line)))
            .collect();
        Self {
            rows: Vec::new(),
            changes: 0,
            cut: text.lines().nth(LINES).is_some(),
            shift: 0.,
            longest: lines.iter().map(|l| l.1.chars().count()).max().unwrap_or(0),
            alone: Some(lines),
        }
    }

    pub fn new(left: &str, right: &str) -> Self {
        let cut = [left, right]
            .iter()
            .any(|text| text.lines().nth(LINES).is_some());
        let first = |text: &str| -> String { text.split_inclusive('\n').take(LINES).collect() };
        let (left, right) = (first(left), first(right));
        let diff = TextDiff::configure()
            .timeout(std::time::Duration::from_millis(1_500))
            .diff_lines(&left, &right);
        let mut rows = Vec::new();
        let (mut same, mut gone, mut came) = (Vec::new(), Vec::new(), Vec::new());
        let mut changes = 0;
        let line = |index: Option<usize>, text: &str| (index.unwrap_or(0) + 1, clean(text));
        let mut settle = |gone: &mut Vec<Line>, came: &mut Vec<Line>, rows: &mut Vec<Row>| {
            changes += gone.len().max(came.len());
            let (mut gone, mut came) = (gone.drain(..), came.drain(..));
            loop {
                match (gone.next(), came.next()) {
                    (None, None) => break,
                    (left, right) => rows.push(Row::Differs(left, right)),
                }
            }
        };
        for change in diff.iter_all_changes() {
            match change.tag() {
                ChangeTag::Equal => {
                    settle(&mut gone, &mut came, &mut rows);
                    same.push((
                        line(change.old_index(), change.value()),
                        line(change.new_index(), change.value()),
                    ));
                    continue;
                }
                ChangeTag::Delete => gone.push(line(change.old_index(), change.value())),
                ChangeTag::Insert => came.push(line(change.new_index(), change.value())),
            }
            fold(&mut same, &mut rows, true);
        }
        settle(&mut gone, &mut came, &mut rows);
        fold(&mut same, &mut rows, false);
        let longest = left
            .lines()
            .chain(right.lines())
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(0)
            .min(2_000);
        Self {
            rows,
            alone: None,
            changes,
            cut,
            shift: 0.,
            longest,
        }
    }

    pub fn changes(&self) -> usize {
        self.changes
    }
    /// "2 lines changed, 1 added", for a file whose lines are called `unit`.
    pub fn says(&self, unit: &str) -> Vec<String> {
        let count = |wanted: [bool; 2]| {
            self.rows
                .iter()
                .filter(|r| matches!(r, Row::Differs(a, b) if [a.is_some(), b.is_some()] == wanted))
                .count()
        };
        let mut said = String::new();
        for (many, what) in [
            (count([true, true]), "changed"),
            (count([false, true]), "added"),
            (count([true, false]), "removed"),
        ] {
            match (many, said.is_empty()) {
                (0, _) => {}
                (many, true) => {
                    said = format!("{many} {unit}{} {what}", if many == 1 { "" } else { "s" })
                }
                (many, false) => said.push_str(&format!(", {many} {what}")),
            }
        }
        if said.is_empty() {
            Vec::new()
        } else {
            vec![said]
        }
    }

    pub fn show(&mut self, ui: &mut Ui, names: [&str; 2], height: f32) {
        let top = ui.next_widget_position().y;
        if self.alone.is_none() {
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
            theme::pane_titles(ui, bar, names);
        }
        if self.cut {
            ui.label(theme::soft(format!(
                "Only the first {LINES} lines are shown."
            )));
        }
        let height = (height - (ui.next_widget_position().y - top)).max(60.);
        let area = Rect::from_min_size(
            ui.next_widget_position(),
            vec2(ui.available_width(), height),
        );
        self.move_sideways(ui, area);
        let count = self.alone.as_ref().map_or(self.rows.len(), Vec::len);
        let mut opened = None;
        egui::ScrollArea::vertical()
            .id_salt("text")
            .auto_shrink([false, false])
            .max_height(height)
            .show_rows(ui, ROW, count, |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.;
                for number in range {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                    if let Some(lines) = &self.alone {
                        self.half(ui, rect, Some(&lines[number]), None, None);
                        continue;
                    }
                    let (left, right) = rect.split_left_right_at_x(rect.center().x);
                    match &self.rows[number] {
                        Row::Same(a, b) => {
                            self.half(ui, left, Some(a), None, None);
                            self.half(ui, right, Some(b), None, None);
                        }
                        Row::Differs(a, b) => {
                            let apart = a.as_ref().zip(b.as_ref()).map(|(a, b)| apart(&a.1, &b.1));
                            self.half(
                                ui,
                                left,
                                a.as_ref(),
                                Some(Version::Left),
                                apart.map(|p| p.0),
                            );
                            self.half(
                                ui,
                                right,
                                b.as_ref(),
                                Some(Version::Right),
                                apart.map(|p| p.1),
                            );
                        }
                        Row::Folded(lines) => {
                            let words = format!("{} lines are the same. Show them", lines.len());
                            ui.painter().rect_filled(
                                rect,
                                0,
                                if response.hovered() {
                                    theme::CHOSEN
                                } else {
                                    theme::BAR
                                },
                            );
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                &words,
                                theme::plain(12.),
                                theme::SECONDARY,
                            );
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &words)
                            });
                            if response.clicked() {
                                opened = Some(number);
                            }
                        }
                    }
                }
            });
        if self.alone.is_none() {
            let middle = area.center().x.round();
            ui.painter().vline(
                middle,
                area.y_range(),
                egui::Stroke::new(1.0_f32, theme::LINE),
            );
        }
        if let Some(number) = opened {
            if let Row::Folded(lines) = self.rows.remove(number) {
                self.rows.splice(
                    number..number,
                    lines.into_iter().map(|(a, b)| Row::Same(a, b)),
                );
            }
        }
    }

    /// Long lines move on both sides at once, with the sideways wheel or Shift and the wheel.
    fn move_sideways(&mut self, ui: &Ui, area: Rect) {
        let letter = ui.fonts(|f| f.glyph_width(&font(), 'm'));
        let room = area.width() / if self.alone.is_some() { 1. } else { 2. } - 60.;
        let most = (self.longest as f32 * letter - room).max(0.);
        if ui.rect_contains_pointer(area) {
            self.shift -= ui.input(|i| i.smooth_scroll_delta.x);
        }
        self.shift = self.shift.clamp(0., most);
    }

    /// One line of one side. `within` is the part of it that is different from the other side.
    fn half(
        &self,
        ui: &Ui,
        rect: Rect,
        line: Option<&Line>,
        tint: Option<Version>,
        within: Option<[usize; 2]>,
    ) {
        let paint = ui.painter_at(rect);
        let Some((number, text)) = line else {
            paint.rect_filled(rect, 0, Color32::from_rgb(246, 247, 244));
            return;
        };
        if let Some(tint) = tint {
            paint.rect_filled(rect, 0, tint.pale());
        }
        let gutter = Rect::from_min_size(rect.min, vec2(44., rect.height()));
        let ink = tint.map_or(theme::INK, Version::ink);
        let place = Rect::from_min_max(pos2(gutter.right() + 8., rect.top()), rect.max);
        let galley = paint.layout_no_wrap(text.clone(), font(), ink);
        let at = pos2(
            place.left() - self.shift,
            rect.center().y - galley.size().y / 2.,
        );
        let paint = ui.painter_at(place.intersect(ui.clip_rect()));
        if let (Some(tint), Some([from, to])) = (tint, within) {
            let x = |n: usize| at.x + galley.pos_from_ccursor(egui::text::CCursor::new(n)).left();
            paint.rect_filled(
                Rect::from_min_max(
                    pos2(x(from), rect.top() + 1.),
                    pos2(x(to), rect.bottom() - 1.),
                ),
                3,
                tint.strong(),
            );
        }
        paint.galley(at, galley, ink);
        ui.painter_at(gutter.intersect(ui.clip_rect())).text(
            pos2(gutter.right() - 4., rect.center().y),
            egui::Align2::RIGHT_CENTER,
            number.to_string(),
            FontId::monospace(10.5),
            Color32::from_rgb(140, 158, 145),
        );
    }
}

fn font() -> FontId {
    FontId::monospace(12.)
}

/// Keep the equal lines next to a change and fold the others away.
fn fold(same: &mut Vec<(Line, Line)>, rows: &mut Vec<Row>, change_follows: bool) {
    let before = if rows.is_empty() { 0 } else { CONTEXT };
    let after = if change_follows { CONTEXT } else { 0 };
    // A fold takes a row itself, so folding a line or two would save nothing.
    if same.len() > before + after + 3 {
        let mut lines = std::mem::take(same);
        let tail = lines.split_off(lines.len() - after);
        let middle = lines.split_off(before);
        rows.extend(lines.into_iter().map(|(a, b)| Row::Same(a, b)));
        rows.push(Row::Folded(middle));
        rows.extend(tail.into_iter().map(|(a, b)| Row::Same(a, b)));
    } else {
        rows.extend(same.drain(..).map(|(a, b)| Row::Same(a, b)));
    }
}

/// The part of two lines that is not the same, counted in letters. Nothing when that is nearly everything.
fn apart(a: &str, b: &str) -> ([usize; 2], [usize; 2]) {
    let (one, two): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let start = one.iter().zip(&two).take_while(|(x, y)| x == y).count();
    let shorter = one.len().min(two.len()) - start;
    let end = one
        .iter()
        .rev()
        .zip(two.iter().rev())
        .take(shorter)
        .take_while(|(x, y)| x == y)
        .count();
    if start + end < 3 {
        return ([0, 0], [0, 0]);
    }
    ([start, one.len() - end], [start, two.len() - end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(n: usize) -> String {
        (1..=n).map(|n| format!("line {n}\n")).collect()
    }

    #[test]
    fn a_change_is_beside_its_counterpart_and_equal_lines_fold() {
        let left = numbered(40);
        let right = left
            .replace("line 20\n", "line twenty\n")
            .replace("line 30\n", "");
        let mut c = Comparison::new(&left, &right);
        assert_eq!(c.changes(), 2);
        let differing: Vec<_> = c
            .rows
            .iter()
            .filter(|r| matches!(r, Row::Differs(..)))
            .collect();
        assert_eq!(
            differing[0],
            &Row::Differs(
                Some((20, "line 20".into())),
                Some((20, "line twenty".into()))
            )
        );
        assert_eq!(
            differing[1],
            &Row::Differs(Some((30, "line 30".into())), None)
        );
        let folded: Vec<usize> = c
            .rows
            .iter()
            .filter_map(|r| {
                if let Row::Folded(l) = r {
                    Some(l.len())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            folded,
            [16, 7],
            "three lines stay on each side of a change, and seven are left between them"
        );
        // Every line is there once when the folds are open.
        let mut left_lines = 0;
        for row in c.rows.drain(..) {
            left_lines += match row {
                Row::Same(..) | Row::Differs(Some(_), _) => 1,
                Row::Differs(None, _) => 0,
                Row::Folded(lines) => lines.len(),
            };
        }
        assert_eq!(left_lines, 40);
    }

    #[test]
    fn windows_line_ends_and_control_signs_do_not_disturb() {
        let c = Comparison::new("a\r\nb\u{1b}[2J\r\n", "a\r\nb\r\n");
        assert_eq!(c.changes(), 1);
        assert!(
            matches!(&c.rows[1], Row::Differs(Some((2, a)), Some((2, b))) if a == "b\u{fffd}[2J" && b == "b")
        );
    }

    #[test]
    fn only_the_different_part_of_a_line_is_marked() {
        assert_eq!(
            apart("DEAD_TIME_NS 55", "DEAD_TIME_NS 60"),
            ([13, 15], [13, 15])
        );
        assert_eq!(apart("aaa", "aaaa"), ([3, 3], [3, 4]));
        assert_eq!(apart("x", "y"), ([0, 0], [0, 0]));
    }

    #[test]
    fn a_file_without_end_does_not_stop_the_program() {
        let long = numbered(LINES + 10);
        let c = Comparison::new(&long, &long.replace("line 5\n", "line five\n"));
        assert!(c.cut && c.changes() == 1);
        assert!(
            read(b"text \xc3\xa9").is_some()
                && read(b"\0\x01").is_none()
                && read(b"\xff\xfe").is_none()
        );
    }
}
