//! Drawings of KiCad boards and circuits, from small files written out here.
use super::{
    art::{Ink, Words},
    preview::{decode, Preview},
    scene::{Pair, Scene},
};

fn read(name: &str, text: &str) -> Scene {
    match decode(name, "", text.as_bytes()) {
        Ok(Preview::Objects(scene)) => scene,
        Ok(_) => panic!("{name} is not drawn"),
        Err(error) => panic!("{name}: {error}"),
    }
}

/// A part at a place, a track of some width, and whatever else.
fn board(x: f32, width: f32, more: &str) -> Scene {
    let text = format!(
        r#"(kicad_pcb (version 20241229) (net 0 "") (net 1 "/VBUS")
        (gr_rect (start 0 0) (end 40 30) (layer "Edge.Cuts") (uuid "edge"))
        (footprint "R_0402" (layer "F.Cu") (uuid "part") (at {x} 10)
          (property "Reference" "R5" (at 0 -1 0) (layer "F.SilkS") (effects (font (size 1 1))))
          (property "Value" "75" (at 0 1 0) (layer "F.Fab") (effects (font (size 1 1))))
          (pad "1" smd rect (at -0.5 0) (size 0.5 0.5) (layers "F.Cu") (net 1 "/VBUS"))
          (pad "2" smd rect (at 0.5 0) (size 0.5 0.5) (layers "F.Cu") (net 0 "")))
        (segment (start 5 5) (end 25 5) (width {width}) (layer "F.Cu") (net 1) (uuid "track"))
        {more})"#
    );
    read("board.kicad_pcb", &text)
}

fn printed(scene: &Scene) -> Vec<&Words> {
    scene
        .art
        .words
        .iter()
        .filter(|w| matches!(w.ink, Ink::FrontSilk | Ink::BackSilk))
        .collect()
}

#[test]
fn a_part_moved_on_a_board_and_a_wider_track_are_differences_that_matter() {
    let pair = Pair::new([board(10., 0.25, ""), board(12.5, 0.5, "")]);
    let matter: Vec<String> = pair
        .deltas
        .iter()
        .filter(|d| !d.layout)
        .map(|d| d.words())
        .collect();
    assert_eq!(
        matter,
        ["R5 moved by 2.5 mm", "Track VBUS width: 0.25 mm to 0.5 mm"]
    );
    assert!(Pair::new([board(10., 0.25, ""), board(10., 0.25, "")])
        .deltas
        .is_empty());
}

#[test]
fn a_symbol_moved_on_a_sheet_is_only_drawn_differently() {
    let sheet = |x: f32, value: &str| {
        let text = format!(
            r#"(kicad_sch (version 20250114) (lib_symbols (symbol "Device:R" (symbol "R_0_1" (rectangle (start -1 -2.5) (end 1 2.5)))
                (symbol "R_1_1" (pin passive line (at 0 3.8 270) (length 1.3)) (pin passive line (at 0 -3.8 90) (length 1.3)))))
            (symbol (lib_id "Device:R") (at {x} 50 0) (unit 1) (uuid "r5")
              (property "Reference" "R5" (at 52 49 0)) (property "Value" "{value}" (at 52 51 0))))"#
        );
        read("filter.kicad_sch", &text)
    };
    let moved = Pair::new([sheet(50., "75"), sheet(60., "75")]);
    assert!(!moved.deltas.is_empty() && moved.deltas.iter().all(|d| d.layout));
    let changed = Pair::new([sheet(50., "75"), sheet(50., "33")]);
    let matter: Vec<String> = changed
        .deltas
        .iter()
        .filter(|d| !d.layout)
        .map(|d| d.words())
        .collect();
    assert_eq!(matter.len(), 1);
    assert!(
        matter[0].starts_with("R5 ") && matter[0].ends_with("75 to 33"),
        "{matter:?}"
    );
}

#[test]
fn printed_text_has_its_lines_and_its_side() {
    let scene = board(
        10.,
        0.25,
        r#"(gr_text "First line\nSecond \"line\"\n" (at 20 20 0) (layer "F.SilkS") (uuid "a") (effects (font (size 1 1)) (justify left bottom)))
           (gr_text "Seen from behind" (at 30 20 0) (layer "B.SilkS") (uuid "b") (effects (font (size 1 1)) (justify left bottom mirror)))"#,
    );
    let words = printed(&scene);
    let front = words.iter().find(|w| w.text.starts_with("First")).unwrap();
    assert_eq!(
        (front.text.as_str(), front.anchor),
        ("First line\nSecond \"line\"", [0., 1.])
    );
    // It starts at its place and runs to the left, as the back of a board is seen through the front.
    let back = words.iter().find(|w| w.ink == Ink::BackSilk).unwrap();
    assert_eq!(
        (back.text.as_str(), back.anchor),
        ("Seen from behind", [1., 1.])
    );
}

/// Words of a part in every way that it can lie and that they can be written in, against where KiCad 10 puts them. Each
/// digit is one of them: 4 when the words run up, 2 when their right end is at their place, 1 when their lower end is.
#[test]
fn words_of_turned_and_mirrored_parts_run_as_in_kicad() {
    let kicad = "012357461032465723017564574632104657230175641032321064752301756410324657647501237564103246572301";
    let mut parts = String::new();
    for angle in [0, 90, 180, 270] {
        for mirror in ["", "(mirror x)", "(mirror y)"] {
            for turned in [0, 90] {
                for side in ["left", "right"] {
                    for level in ["top", "bottom"] {
                        parts += &format!(
                            r#"(symbol (lib_id "Device:R") (at 50 50 {angle}) {mirror} (unit 1) (uuid "{}")
                            (property "Value" "75" (at 50 50 {turned}) (effects (font (size 1.27 1.27)) (justify {side} {level}))))"#,
                            parts.len()
                        );
                    }
                }
            }
        }
    }
    let sheet = read(
        "words.kicad_sch",
        &format!(r#"(kicad_sch (version 20250114) (lib_symbols (symbol "Device:R")) {parts})"#),
    );
    let mine: String = sheet
        .art
        .words
        .iter()
        .map(|w| {
            char::from(b'0' + 4 * u8::from(w.upright) + 2 * w.anchor[0] as u8 + w.anchor[1] as u8)
        })
        .collect();
    assert_eq!(mine, kicad);
}
