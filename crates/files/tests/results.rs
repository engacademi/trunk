//! Results leave as tables that other programs read, and digital recordings also as VCD.
mod common;
use base64::{engine::general_purpose::STANDARD, Engine};
use common::{choose, edit, files, names};
use flate2::{write::GzEncoder, Compression};
use serde_json::{json, Value};
use std::io::Write;
use trunk_files::{Back, Choices, Kind, Written};

/// What Animation keeps of a hinge that was played, saved by the website.
const HINGE: &str = include_str!("fixtures/hinge.studies.json");
/// Written by Icarus Verilog 12, shortened.
const TRACE: &str = "$date\n\tSun\n$end\n$timescale\n\t10ps\n$end\n$scope module tb $end\n$var wire 1 ! clk $end\n$var wire 8 # count [7:0] $end\n\
$var reg 64 ) wide [63:0] $end\n$var integer 32 * k [31:0] $end\n$var real 1 + level $end\n$scope module dut $end\n$var wire 1 ! clk $end\n\
$upscope $end\n$upscope $end\n$enddefinitions $end\n$comment A note with 1! inside $end\n#0\n$dumpvars\n\
bx #\nr0.5 +\nb11111111111111111111111111111101 *\nb1101111010101101101111101110111100000000000000000000000000000001 )\n0!\n$end\n\
#5\n1!\nb1z #\n#6\n1!\n#1000\n0!\nb101 #\nr-1.25e-07 +\nb111 *\nb0 )\n";

fn write(name: &str, master: &Value, choices: &Choices) -> Written {
    files()
        .write(name, master.to_string().as_bytes(), choices)
        .unwrap()
}
fn table<'a>(written: &'a Written, name: &str) -> Vec<&'a str> {
    let file = written
        .files
        .iter()
        .find(|file| file.name == name)
        .unwrap_or_else(|| panic!("{name} is not in {:?}", names(written)));
    assert_eq!(file.back, Back::Copy);
    let text = std::str::from_utf8(&file.bytes).unwrap();
    assert_eq!(text.starts_with('\u{feff}'), !text.is_ascii());
    text.trim_start_matches('\u{feff}')
        .strip_suffix("\r\n")
        .unwrap()
        .split("\r\n")
        .collect()
}
/// A design that has no other file stays the Eng Academi file, and says why.
fn kept(name: &str, master: &Value, why: &str) {
    let written = write(name, master, &Choices::default());
    assert_eq!(
        (names(&written), &written.files[0].bytes[..]),
        (vec![name], master.to_string().as_bytes())
    );
    assert!(
        written.notes.len() == 1 && written.notes[0].contains(why),
        "{:?}",
        written.notes
    );
}
fn recording(trace: &str) -> Value {
    json!({"format": "engacademi.waveform.v1", "branch": "main", "input": {}, "capture": {"sourceRun": "7", "result": {"vcd": trace}}})
}

#[test]
fn a_recording_is_a_table_or_the_trace_itself() {
    let master = recording(TRACE);
    let written = write("run 1.eawave.json", &master, &Choices::default());
    assert_eq!(
        (names(&written), written.kinds.clone()),
        (vec!["run 1.csv"], vec![Kind::Results])
    );
    assert_eq!(
        table(&written, "run 1.csv"),
        [
            "Time (ps),tb.clk,tb.count[7:0],tb.wide[63:0],tb.k[31:0],tb.level,tb.dut.clk",
            "0,0,x,0xDEADBEEF00000001,-3,0.5,0",
            "50,1,b1z,0xDEADBEEF00000001,-3,0.5,1",
            "10000,0,5,0x0,7,-0.000000125,0",
        ]
    );
    let vcd = write("run 1.eawave.json", &master, &choose(Kind::Results, "vcd"));
    assert_eq!(
        (names(&vcd), &vcd.files[0].bytes[..], vcd.files[0].back),
        (vec!["run 1.vcd"], TRACE.as_bytes(), Back::Copy)
    );

    for broken in [
        "",
        "hello",
        "$timescale 1ps $end $enddefinitions $end #5 #4",
        "$enddefinitions $end #0",
        "$timescale 1ps $end $var wire 4 ! a $end $enddefinitions $end #0 b=1+2 !",
    ] {
        let written = write("run.eawave.json", &recording(broken), &Choices::default());
        assert_eq!(names(&written), ["run.vcd"], "{broken}");
        assert_eq!(
            written.notes,
            ["run holds a recording that Trunk cannot read, so it is written as run.vcd."]
        );
    }
}

#[test]
fn a_small_recording_does_not_become_a_huge_table() {
    let many: String = (0..4000)
        .map(|n| format!("$var wire 1 a{n} s{n} $end\n"))
        .collect();
    let changes: String = (0..100_000)
        .map(|n| format!("#{n}\n{}a7\n", n % 2))
        .collect();
    let trace = format!("$timescale 1ns $end\n{many}$enddefinitions $end\n{changes}");
    let written = write("run.eawave.json", &recording(&trace), &Choices::default());
    assert_eq!(names(&written), ["run.vcd"]);
    assert_eq!(
        written.notes,
        ["run would be a table of more than 64 MB, so it is written as run.vcd."]
    );
}

#[test]
fn a_study_gives_the_tables_of_its_last_run() {
    let master: Value = serde_json::from_str(HINGE).unwrap();
    let written = write("Hinge.studies.json", &master, &Choices::default());
    assert_eq!(
        names(&written),
        [
            "Hinge/Summary.csv",
            "Hinge/Graphs.csv",
            "Hinge/Collisions.csv",
            "Hinge/Highest values.csv"
        ]
    );
    assert_eq!(
        (&written.kinds[..], written.notes.len()),
        (&[Kind::Study][..], 0)
    );
    assert_eq!(
        table(&written, "Hinge/Graphs.csv")[..3],
        [
            "Time (s),Hinge 1: position (°),Hinge 1: speed (°/s),Hinge 1: acceleration (°/s²)",
            "0,0,45,0",
            "0.2,9,45,0",
        ]
    );
    assert_eq!(
        table(&written, "Hinge/Collisions.csv"),
        [
            "Parts,First touch,Last touch,Most shared volume",
            "Arm_moving and Stop_post_fixed,0.8523 s,2 s,12.5 mm³",
        ]
    );
    let summary = table(&written, "Hinge/Summary.csv");
    for line in [
        "Name,Value,Unit",
        "Top speed of Hinge 1,45,°/s",
        "Parts,\"3: Arm_moving, Pin_fixed, Stop_post_fixed\",",
        "Made,2026-12-22T10:00:00.000Z,",
    ] {
        assert!(summary.contains(&line), "{line} is not in {summary:?}");
    }

    let mut later = master.clone();
    later["content"]["records"]["Animation"]["played"]["outOfDate"] = true.into();
    let later = write("Hinge.studies.json", &later, &Choices::default());
    assert!(table(&later, "Hinge/Summary.csv")
        .contains(&"Note,The design was changed after this result was made.,"));
    kept("Hinge.studies.json", &json!({"hash": "", "content": {"format": "engacademi.mechanical.studies.v1", "records": {"Animation": {"assembly": {}}}}}),
        "Hinge has no results yet. Run it in Mechanical and save it again to get tables. Trunk keeps the Eng Academi file.");
    kept(
        "Hinge.studies.json",
        &json!({"hash": "", "content": {"format": "engacademi.mechanical.studies.v2", "records": {}}}),
        "is not a result that Trunk can read",
    );
}

/// The container of a solved part: a header, then the arrays, each at a multiple of eight.
fn solved(change: impl Fn(&mut Value)) -> Vec<u8> {
    let nodes: [f32; 12] = [0., 0., 0., 10., 0., 0., 0., 10., 0., 0., 0., 10.];
    let moves: [f32; 12] = [0., 0., 0., 0.1, 0., 0., 0., 0., 0., 0., 0., -0.25];
    let stress: [f32; 24] = std::array::from_fn(|at| {
        if at < 6 {
            [1e6, 2e6, 3e6, 4e6, 5e6, 6e6][at]
        } else {
            0.
        }
    });
    let heat: [f32; 4] = [293.15, 303.15, 273.15, 273.15];
    let floats = |numbers: &[f32]| {
        numbers
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect::<Vec<u8>>()
    };
    let whole = |numbers: &[u32]| {
        numbers
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect::<Vec<u8>>()
    };
    let (mut data, mut arrays) = (Vec::new(), json!({}));
    for (name, kind, components, bytes) in [
        ("nodes", "f32", 3, floats(&nodes)),
        ("elements", "u32", 4, whole(&[0, 1, 2, 3])),
        ("elementBody", "u8", 1, vec![1]),
        ("all.u", "f32", 3, floats(&moves)),
        ("all.stress", "f32", 6, floats(&stress)),
        ("all.t", "f32", 1, floats(&heat)),
        ("mode0.u", "f32", 3, floats(&moves)),
    ] {
        data.resize(data.len().next_multiple_of(8), 0);
        let size = if kind == "u8" { 1 } else { 4 };
        arrays[name] = json!({"type": kind, "components": components, "offset": data.len(), "count": bytes.len() / size / components});
        data.extend(bytes);
    }
    let mut header = json!({"version": 1, "engine": {"mesher": "m", "solver": "CalculiX 2.22"}, "bodies": [{"id": "b0"}, {"id": "b1"}],
        "cases": [{"id": "all", "maxVonMisesPa": 192835342.60607788, "maxDisplacementMM": 0.25, "safetyFactor": 1.5, "minK": 273.15, "maxK": 303.15}],
        "modes": [{"hz": 120.5}], "arrays": arrays});
    change(&mut header);
    let header = header.to_string();
    let mut file = [
        &b"EAF1"[..],
        &(header.len() as u32).to_le_bytes(),
        header.as_bytes(),
    ]
    .concat();
    file.resize(file.len().next_multiple_of(8), 0);
    file.extend(data);
    file
}
fn simulation(solved: Value) -> Value {
    let mut run = json!({"key": "k", "at": "2026-12-22T10:00:00.000Z", "names": {"bodies": {"b1": "Bracket, left"}, "items": {"all": "Everything"}}, "yields": {}, "held": []});
    for (key, value) in solved.as_object().unwrap() {
        run[key] = value.clone();
    }
    json!({"hash": "", "content": {"format": "engacademi.mechanical.studies.v1", "records": {"Simulation": {"part": {"version": 1, "design": "bracket", "setup": {}, "combos": [], "solved": run}}}}})
}

#[test]
fn a_solved_part_gives_a_row_for_every_node() {
    let mut packed = GzEncoder::new(Vec::new(), Compression::default());
    packed.write_all(&solved(|_| {})).unwrap();
    let packed = STANDARD.encode(packed.finish().unwrap());
    let written = write(
        "part.studies.json",
        &simulation(json!({"eaf": packed, "notes": ["Only a guide."]})),
        &Choices::default(),
    );
    assert_eq!(
        names(&written),
        [
            "part/Summary.csv",
            "part/Everything.csv",
            "part/Shape 1.csv"
        ]
    );
    let rows = table(&written, "part/Everything.csv");
    assert_eq!(rows[0], "Node,Body,X (mm),Y (mm),Z (mm),Move X (mm),Move Y (mm),Move Z (mm),Stress XX (MPa),Stress YY (MPa),Stress ZZ (MPa),Shear XY (MPa),Shear YZ (MPa),Shear XZ (MPa),Von Mises (MPa),Temperature (°C)");
    assert_eq!(
        rows[1],
        "1,\"Bracket, left\",0,0,0,0,0,0,1,2,3,4,5,6,15.29706,20"
    );
    assert_eq!(
        rows[4],
        "4,\"Bracket, left\",0,0,10,0,0,-0.25,0,0,0,0,0,0,0,0"
    );
    assert_eq!(
        table(&written, "part/Shape 1.csv")[2],
        "2,\"Bracket, left\",10,0,0,0.1,0,0"
    );
    assert_eq!(
        table(&written, "part/Summary.csv"),
        [
            "Name,Value,Unit",
            "Title,Simulation of bracket,",
            "Solver,CalculiX 2.22,",
            "Made,2026-12-22T10:00:00.000Z,",
            "Note,Only a guide.,",
            "Everything: highest stress,192.8353,MPa",
            "Everything: largest movement,0.25,mm",
            "Everything: safety factor,1.5,",
            "Everything: lowest temperature,0,°C",
            "Everything: highest temperature,30,°C",
            "Shape 1: frequency,120.5,Hz"
        ]
    );

    kept("part.studies.json", &simulation(json!({"file": {"name": "a-1.results.eaf1.gz", "sha256": "", "bytes": 1}})),
        "part keeps its solved numbers in a-1.results.eaf1.gz, which only the website reads. Trunk keeps the Eng Academi file.");
    let whole = solved(|_| {});
    let lying: [&dyn Fn(&mut Value); 4] = [
        &|header| header["arrays"]["all.u"]["count"] = json!(1_u64 << 62),
        &|header| header["arrays"]["all.u"]["offset"] = json!(u64::MAX),
        &|header| header["arrays"]["nodes"]["components"] = json!(0),
        &|header| header["arrays"]["all.stress"]["count"] = json!(2),
    ];
    for bytes in lying.iter().map(solved).chain([
        whole[..whole.len() - 60].to_vec(),
        whole[..40].to_vec(),
        vec![],
    ]) {
        kept(
            "part.studies.json",
            &simulation(json!({"eaf": STANDARD.encode(bytes)})),
            "holds solved numbers that Trunk cannot read",
        );
    }
}

#[test]
fn a_figure_with_two_results_gives_each_its_folder() {
    let result = |title: &str| {
        json!({"title": title, "source": "", "engine": "", "metrics": {"Gain": 2.5}, "tone": "good",
        "series": [{"name": "Out", "xLabel": "Time (s)", "yLabel": "Voltage (V)", "x": [0.0, 1e-7], "y": [0.1, -2]},
            {"name": "Phase", "xLabel": "Frequency (Hz)", "yLabel": "Phase", "x": [1.0], "y": [90]}],
        "tables": [{"name": "../../escape", "head": ["Part", "Note"], "rows": [["=HYPERLINK(\"http://x\")", null], [-5, "a\nb"]]}, {"name": "Empty", "head": [], "rows": []}],
        "field": {"label": "Stress", "nodes": [[0, 1, 2]], "faces": [], "values": [7]}})
    };
    let figure =
        json!({"format": "ea.showcase-figure.v1", "results": [result("Before"), result("..")]});
    let written = write("both.eafigure.json", &figure, &Choices::default());
    assert_eq!(
        names(&written),
        [
            "both/Before/Summary.csv",
            "both/Before/Out.csv",
            "both/Before/Phase.csv",
            "both/Before/..-..-escape.csv",
            "both/Before/Stress.csv",
            "both/Table.csv",
            "both/Table 2.csv",
            "both/Table 3.csv",
            "both/Table 4.csv",
            "both/Table 5.csv"
        ]
    );
    assert_eq!(
        table(&written, "both/Before/Out.csv"),
        ["Time (s),Out (V)", "0,0.1", "0.0000001,-2"]
    );
    assert_eq!(
        table(&written, "both/Before/..-..-escape.csv"),
        [
            "Part,Note",
            "\"'=HYPERLINK(\"\"http://x\"\")\",",
            "-5,\"a\nb\""
        ]
    );
    assert_eq!(
        table(&written, "both/Before/Stress.csv"),
        ["X,Y,Z,Stress", "0,1,2,7"]
    );
    kept(
        "x.eafigure.json",
        &json!({"format": "ea.showcase-figure.v2", "results": []}),
        "x is not a result that Trunk can read.",
    );
}

#[test]
fn material_selections_are_one_table() {
    let item = json!({"name": "Lid gasket", "kind": "interface", "quantity": 2, "function": "Seal", "family": "Elastomer", "lowK": 253, "highK": 423.15, "requireService": true,
        "limits": [{"axis": "elongation", "direction": "min", "value": 200, "unit": "%", "label": "Stretch"}, {"axis": "density", "direction": "max", "value": 1500, "unit": "kg/m3", "enabled": false}],
        "objectives": [{"axis": "strength", "direction": "max", "weight": 2}], "customMaterials": [{"id": "own-1", "name": "Our rubber"}],
        "assignment": {"status": "provisional", "grade": "own-1", "revision": "r", "condition": "cured", "rationale": "Cheap", "tests": ""}});
    let document = json!({"format": "engacademi.eamat", "schemaVersion": 1, "designId": "d", "catalog": "c1", "selected": "a", "items": {"a": item}});
    for master in [
        document.clone(),
        json!({"workspace": {"branch": "main", "lineage": "d"}, "document": document}),
    ] {
        let written = write("Lid.eamat.json", &master, &Choices::default());
        assert_eq!(table(&written, "Lid.csv")[1], "Lid gasket,interface,2,Seal,Elastomer,253,423.15,Stretch at least 200 %,\"high strength, weight 2\",Our rubber,provisional,cured,Cheap,,c1");
    }
}

#[test]
fn a_changed_table_does_not_change_the_result() {
    let master = recording(TRACE).to_string().into_bytes();
    let back = edit(
        &files(),
        "run.eawave.json",
        &master,
        &Choices::default(),
        &[("run.csv", Some(b"changed"))],
    )
    .unwrap();
    assert_eq!((back.master, back.loses.len()), (master, 0));
    assert_eq!(
        back.notes,
        ["run.csv was made for viewing. The change in it is not saved with the design."]
    );
}
