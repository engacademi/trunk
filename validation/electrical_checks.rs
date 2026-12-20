use crate::{
    canvas::Canvas,
    scene::{Pair, Scene},
    schematic,
};
use serde_json::{json, Value};

fn analog_before() -> Value {
    serde_json::from_slice(include_bytes!("../examples/compare/main/filter.easim.json")).unwrap()
}
fn analog_after() -> Value {
    let mut doc = analog_before();
    let c = &mut doc["design"]["nodes"][4];
    c["params"]["values"]["value"] = json!("2.2u");
    c["params"]["values"]["esr"] = json!("12");
    c["params"]["reference"] = json!("C2");
    c["params"]["rotation"] = json!(180);
    c["params"]["mirrored"] = json!(true);
    c["position"] = json!({"x":960,"y":320});
    let edge = &mut doc["design"]["edges"][3];
    edge["input"] = json!("n");
    edge["from"] = json!("resistor");
    doc
}
fn read(doc: &Value) -> Scene {
    schematic::parse(&serde_json::to_vec(doc).unwrap()).unwrap()
}
fn pair(a: &Value, b: &Value) -> Pair {
    Pair::new([read(a), read(b)])
}
#[test]
fn independent_electrical_differences_and_focus() {
    let (a, b) = (analog_before(), analog_after());
    let p = pair(&a, &b);
    let expected = [
        (
            "analog/node/capacitor",
            "Position  (1010, 310) → (960, 320)",
        ),
        ("analog/node/capacitor", "Mirrored  false → true"),
        ("analog/node/capacitor", "Reference  C1 → C2"),
        ("analog/node/capacitor", "Rotation  90° → 180°"),
        ("analog/node/capacitor", "Series resistance  0 Ω → 12 Ω"),
        ("analog/node/capacitor", "Capacitance  1 µF → 2.2 µF"),
        (
            "analog/wire/wire-4",
            "Source pin  series-current.n → resistor.n",
        ),
        (
            "analog/wire/wire-4",
            "Destination pin  capacitor.p → capacitor.n",
        ),
    ];
    assert_eq!(
        p.deltas
            .iter()
            .map(|d| (d.id.as_str(), d.detail.as_str()))
            .collect::<Vec<_>>(),
        expected
    );
    let mut view = Canvas::new(p);
    for (i, (id, _)) in expected.iter().enumerate() {
        view.focus(i);
        assert_eq!(view.selected, Some(i));
        assert!(view.pair.scenes.iter().all(|s| s.objects.contains_key(*id)));
        let d = &view.pair.deltas[i];
        assert!(d.bounds.span().is_finite());
        assert!(d.properties[0].starts_with("Target  ") && d.properties[1].starts_with("Source  "));
        view.leave_focus();
        assert_eq!(view.selected, None);
    }
}
#[test]
fn device_specific_units_waypoints_and_pin_metadata() {
    let mut a = analog_before();
    a["design"]["nodes"][4]["params"]["definition"] = json!({"pins":[{"id":"vcc","node":"supply","port":"p"},{"id":"tap","node":"tap","port":"p"}]});
    a["design"]["edges"][0]["points"] = json!([{"x":10,"y":20}]);
    let mut b = a.clone();
    let c = &mut b["design"]["nodes"][4];
    c["params"]["device"] = json!("resistor");
    c["params"]["values"]["value"] = json!("2meg");
    c["params"]["definition"]["pins"]
        .as_array_mut()
        .unwrap()
        .reverse();
    c["params"]["definition"]["pins"][0]["port"] = json!("n");
    b["design"]["edges"][0]["points"] = json!([{"x":10,"y":60}]);
    let p = pair(&a, &b);
    let details = p
        .deltas
        .iter()
        .map(|d| d.detail.as_str())
        .collect::<Vec<_>>();
    assert!(details.contains(&"Device  capacitor → resistor"));
    assert!(details.contains(&"Resistance  1 µF → 2 MΩ"));
    assert!(details.contains(&"Pin tap · port  p → n"));
    assert!(details
        .iter()
        .any(|s| s.starts_with("Waypoints  ") && s.contains("60") && s.contains("20")));
    assert!(!details.iter().any(|s| s.contains("Pin vcc")));
    let mut same = a.clone();
    same["design"]["nodes"].as_array_mut().unwrap().reverse();
    same["design"]["edges"].as_array_mut().unwrap().reverse();
    assert!(pair(&a, &same).deltas.is_empty());
    assert_eq!(super::quantity("model_expr(v)", "Ω"), "model_expr(v)");
    assert_eq!(super::quantity("1M", "Ω"), "1 mΩ");
    assert_eq!(super::quantity("2.4V", "V"), "2.4V");
}
#[test]
fn digital_explicit_ids_and_unidentified_wires() {
    let design = |port: u8, use_id: bool| {
        let mut w = json!({"from":"ctrl","to":"gate","port":port});
        if use_id {
            w["id"] = json!("stable-wire");
        }
        json!({"format":"engacademi.easim","schemaVersion":1,"design":{"nodes":[],"edges":[],"digital":{"circuit":{"nodes":[{"id":"ctrl","kind":"INPUT","x":0,"y":0},{"id":"gate","kind":"AND","x":80,"y":0}],"wires":[w]}}}})
    };
    let p = pair(&design(0, true), &design(1, true));
    assert_eq!(p.deltas.len(), 1);
    assert_eq!(p.deltas[0].detail, "Destination pin  gate[0] → gate[1]");
    let p = pair(&design(0, false), &design(1, false));
    assert_eq!(p.deltas.len(), 2);
    assert!(p
        .deltas
        .iter()
        .any(|d| d.detail == "Removed" && d.properties[1].ends_with("gate[0]")));
    assert!(p
        .deltas
        .iter()
        .any(|d| d.detail == "Added" && d.properties[1].ends_with("gate[1]")));
}

#[test]
fn long_property_shows_the_changed_fragment() {
    let mut a = analog_before();
    let shared = "x".repeat(250);
    a["design"]["nodes"][0]["params"]["definition"] = json!({"comment":format!("{shared}left")});
    let mut b = a.clone();
    b["design"]["nodes"][0]["params"]["definition"]["comment"] = json!(format!("{shared}right"));
    let result = pair(&a, &b);
    assert_eq!(result.deltas.len(), 1);
    assert!(result.deltas[0].detail.contains("left") && result.deltas[0].detail.contains("right"));
}
