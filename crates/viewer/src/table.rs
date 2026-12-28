//! The list of differences: which thing, what about it, and its value in each version.
use super::theme::{self, Icon, Names, Version};
use egui::{self, pos2, vec2, Color32, Rect, Sense, Ui, WidgetInfo, WidgetType};

pub struct Row {
    pub item: String,
    pub what: String,
    /// None where the thing does not exist.
    pub values: [Option<String>; 2],
    /// Only how it is drawn. Such rows wait at the end until somebody asks for them.
    pub layout: bool,
}

impl Row {
    /// As a person would say it: "C1 capacitance: 1 µF to 2.2 µF".
    pub fn words(&self) -> String {
        let thing = named(&self.item, &self.what);
        match &self.values {
            [Some(before), Some(after)] => match (before.is_empty(), after.is_empty()) {
                (true, false) => format!("{thing}: now {after}"),
                (false, true) => format!("{thing}: no longer {before}"),
                _ => format!("{thing}: {before} to {after}"),
            },
            [None, Some(_)] if self.what != "Added" => format!("{thing} added"),
            [Some(_), None] if self.what != "Removed" => format!("{thing} removed"),
            _ => thing,
        }
    }
}

/// `C1 capacitance`, and `Bore diameter` for the bore's own `Bore diameter`.
pub(super) fn named(thing: &str, what: &str) -> String {
    if thing.is_empty()
        || what
            .get(..thing.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(thing))
    {
        return what.to_owned();
    }
    // An abbreviation such as `DC value` keeps its capitals.
    let what: String = match what.chars().nth(1).is_some_and(char::is_uppercase) {
        true => what.to_owned(),
        false => what
            .chars()
            .take(1)
            .flat_map(char::to_lowercase)
            .chain(what.chars().skip(1))
            .collect(),
    };
    if what.is_empty() {
        thing.to_owned()
    } else {
        format!("{thing} {what}")
    }
}

/// The same thing said more than once is said once, with how often.
pub(super) fn counted(sentences: impl Iterator<Item = String>) -> Vec<String> {
    let mut said: Vec<(String, usize)> = Vec::new();
    for sentence in sentences {
        if let Some((_, times)) = said.iter_mut().find(|(known, _)| *known == sentence) {
            *times += 1;
        } else if said.len() < SAID {
            said.push((sentence, 1));
        } else {
            break;
        }
    }
    said.into_iter()
        .map(|(sentence, times)| {
            if times == 1 {
                sentence
            } else {
                format!("{sentence} ({times} times)")
            }
        })
        .collect()
}

/// Whoever wants to know more than this looks at the comparison.
const SAID: usize = 40;

#[derive(Default)]
pub struct Table {
    /// Row numbers in the order of the list, those that matter first.
    order: Vec<usize>,
    matter: usize,
    rows: Vec<Row>,
    unfolded: bool,
}

const ROW: f32 = 29.;
const HEAD: f32 = 28.;

impl Table {
    pub fn new(rows: Vec<Row>) -> Self {
        let (mut order, layout): (Vec<usize>, Vec<usize>) =
            (0..rows.len()).partition(|&n| !rows[n].layout);
        let matter = order.len();
        order.extend(layout);
        Self {
            order,
            matter,
            unfolded: matter == 0,
            rows,
        }
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    /// What differs, in words. What only looks different comes last, as one sentence.
    pub fn says(&self) -> Vec<String> {
        let matter = counted(
            self.order[..self.matter]
                .iter()
                .map(|&n| self.rows[n].words()),
        );
        if matter.is_empty() && !self.rows.is_empty() {
            return vec!["Drawn differently".into()];
        }
        matter
    }
    /// How high the list wants to be, within a limit.
    pub fn height(&self, limit: f32) -> f32 {
        let folded = usize::from(self.matter < self.rows.len() && self.matter > 0);
        let shown = if self.unfolded {
            self.rows.len()
        } else {
            self.matter
        } + folded;
        (HEAD + ROW * shown.max(1) as f32 + 6.).min(limit.max(HEAD + ROW * 2.))
    }

    /// Returns the row that was chosen.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        names: &Names,
        selected: Option<usize>,
        height: f32,
    ) -> Option<usize> {
        let width = ui.available_width();
        let (head, _) = ui.allocate_exact_size(vec2(width, HEAD), Sense::hover());
        ui.painter().rect_filled(head, 0, theme::BAR);
        ui.painter().hline(
            head.x_range(),
            head.top(),
            egui::Stroke::new(1.0_f32, theme::LINE),
        );
        let columns = columns(head);
        let count = match self.matter {
            0 => "Nothing that changes how it works".to_owned(),
            1 => "1 difference".to_owned(),
            n => format!("{n} differences"),
        };
        for (column, (text, color)) in columns.iter().zip([
            (count.as_str(), theme::INK),
            ("", theme::SECONDARY),
            (names.title[0], Version::Left.ink()),
            (names.title[1], Version::Right.ink()),
        ]) {
            theme::line(
                ui,
                pos2(column.left(), head.center().y),
                column.width(),
                text,
                theme::bold(12.5),
                color,
            );
        }
        let fold = self.matter > 0 && self.matter < self.rows.len();
        let shown = if self.unfolded {
            self.rows.len()
        } else {
            self.matter
        } + usize::from(fold);
        let mut chosen = None;
        egui::ScrollArea::vertical()
            .id_salt("differences")
            .max_height((height - HEAD).max(ROW))
            .auto_shrink([false, false])
            .show_rows(ui, ROW, shown, |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.;
                for place in range {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                    if fold && place == self.matter {
                        let hidden = self.rows.len() - self.matter;
                        let words = format!("Only drawn differently: {hidden}");
                        response.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::CollapsingHeader,
                                true,
                                self.unfolded,
                                &words,
                            )
                        });
                        let square = Rect::from_center_size(
                            pos2(rect.left() + 18., rect.center().y),
                            vec2(13., 13.),
                        );
                        theme::icon(
                            ui,
                            square,
                            if self.unfolded {
                                Icon::Down
                            } else {
                                Icon::Right
                            },
                            theme::SECONDARY,
                        );
                        theme::line(
                            ui,
                            pos2(rect.left() + 30., rect.center().y),
                            rect.width() - 40.,
                            &words,
                            theme::bold(12.5),
                            theme::SECONDARY,
                        );
                        if response.clicked() {
                            self.unfolded = !self.unfolded;
                        }
                        continue;
                    }
                    let number = self.order[place - usize::from(fold && place > self.matter)];
                    let row = &self.rows[number];
                    self.draw(ui, rect, row, names, selected == Some(number), &response);
                    if response.clicked() {
                        chosen = Some(number);
                    }
                }
            });
        chosen
    }

    fn draw(
        &self,
        ui: &Ui,
        rect: Rect,
        row: &Row,
        names: &Names,
        selected: bool,
        response: &egui::Response,
    ) {
        let what = match &row.values {
            [Some(_), None] => names.only[0],
            [None, Some(_)] => names.only[1],
            _ => &row.what,
        };
        let side = |n: usize| row.values[n].as_deref().unwrap_or("");
        let words = format!(
            "{} {what}. {}: {}. {}: {}",
            row.item,
            names.title[0],
            side(0),
            names.title[1],
            side(1)
        );
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, &words)
        });
        if selected {
            ui.painter().rect_filled(rect, 0, theme::CHOSEN);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 0, theme::HOVER);
        }
        ui.painter().hline(
            rect.x_range(),
            rect.bottom(),
            egui::Stroke::new(1.0_f32, Color32::from_rgb(236, 242, 233)),
        );
        let columns = columns(rect);
        let y = rect.center().y;
        theme::line(
            ui,
            pos2(columns[0].left(), y),
            columns[0].width(),
            &row.item,
            theme::bold(13.),
            theme::INK,
        );
        theme::line(
            ui,
            pos2(columns[1].left(), y),
            columns[1].width(),
            what,
            theme::plain(13.),
            theme::SECONDARY,
        );
        for (n, version) in [Version::Left, Version::Right].into_iter().enumerate() {
            let (text, color) = match &row.values[n] {
                None => ("not there", Color32::from_rgb(150, 164, 153)),
                Some(text) if text.is_empty() => ("empty", Color32::from_rgb(150, 164, 153)),
                Some(text) => (text.as_str(), version.ink()),
            };
            theme::line(
                ui,
                pos2(columns[2 + n].left(), y),
                columns[2 + n].width(),
                text,
                theme::plain(13.),
                color,
            );
        }
        theme::focus_ring(ui, response, 4);
        if response.hovered() {
            response.clone().on_hover_text(words);
        }
    }
}

fn columns(rect: Rect) -> [Rect; 4] {
    let inner = rect.shrink2(vec2(14., 0.));
    let mut left = inner.left();
    [0.25, 0.21, 0.27, 0.27].map(|part| {
        let column = Rect::from_min_size(
            pos2(left, inner.top()),
            vec2(inner.width() * part - 10., inner.height()),
        );
        left += inner.width() * part;
        column
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_only_moved_waits_at_the_end() {
        let row = |item: &str, layout| Row {
            item: item.into(),
            what: "Value".into(),
            values: [Some("1".into()), Some("2".into())],
            layout,
        };
        let mut table = Table::new(vec![
            row("wire", true),
            row("R1", false),
            row("text", true),
            row("C1", false),
        ]);
        assert_eq!(table.order, [1, 3, 0, 2]);
        let folded = table.height(1e4);
        table.unfolded = true;
        assert!(table.height(1e4) > folded);
        assert!(
            Table::new(vec![row("wire", true)]).unfolded,
            "with nothing else to show, they are shown"
        );
    }
}
