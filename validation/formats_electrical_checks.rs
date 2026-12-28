//! Independent format expectations, fixed binary headers and paired committed-revision data.
use super::*;
use serde_json::json;
use std::{hint::black_box, time::Instant};

const BOARD: &str = r#"(kicad_pcb (version 20240108) (generator "pcbnew") (net 1 "GND") (footprint "R_0603" (uuid "r1") (at 10 22 90) (property "Reference" "R1") (pad "1" smd rect (at 0 0) (size 2 3) (layers "F.Cu" "F.Paste"))))"#;
const VCD:&str="$timescale 1 ns $end\n$scope module uut $end\n$var wire 1 ! clk $end\n$var wire 1 ! alias $end\n$var wire 4 ~ bus [3:0] $end\n$upscope $end\n$enddefinitions $end\n$dumpvars\nx!\nb0000 ~\n$end\n#5\n0!\n#10\n1!\nb10xz ~\n#15\nz!\n";
fn read(path: &str, data: &[u8]) -> Document {
    inspect(path, data).unwrap().unwrap()
}
#[test]
fn pcb_paths_survive_order_changes_and_wrapping() {
    let document = read("board.kicad_pcb", BOARD.as_bytes());
    assert_eq!(
        document.value("kicad_pcb/footprint r1/at"),
        Some("10 22 90")
    );
    assert_eq!(
        document.value("kicad_pcb/footprint r1/pad 1/size"),
        Some("2 3")
    );
    assert_eq!(document.value("kicad_pcb/net 1"), Some("1 GND"));
    let modified = BOARD
        .replace("(at 10 22 90)", "(at 10 29 0)")
        .replace("(uuid \"r1\")", "")
        .replace(
            "(property \"Reference\"",
            "(uuid \"r1\") (property \"Reference\"",
        );
    let wrapped = json!({"format":"engacademi.pcb.project.v1","document":{"format":"engacademi.kicad.document.v1","board":modified,"project":"{\"ok\":true}","rules":null},"design":{"id":"project"}});
    let r = read("board.eapcb.json", &serde_json::to_vec(&wrapped).unwrap());
    assert_eq!(r.value("kicad_pcb/footprint r1/at"), Some("10 29 0"));
    assert_eq!(r.value("Design ID"), Some("project"));
    assert!(inspect("wrong.kicad_pcb", b"(footprint \"invalid root\")")
        .unwrap()
        .is_err());
    assert!(inspect("bad.kicad_mod", b"(footprint \"unterminated)")
        .unwrap()
        .is_err());
    assert!(inspect("bad.kicad_sch", ("(".repeat(300)).as_bytes())
        .unwrap()
        .is_err());
    assert_eq!(
        read(
            "board.kicad_dru",
            b"(version 1)(rule \"Default\" (constraint clearance (min 2mm)))"
        )
        .value("rule Default/constraint/min"),
        Some("2mm")
    );
    assert_eq!(read("example.kicad_sym",b"(kicad_symbol_lib (version 20231120) (symbol \"Amp\" (property \"Reference\" \"U\")))").value("kicad_symbol_lib/symbol Amp/property Reference"),Some("Reference U"));
}
#[test]
fn waveform_headers_aliases_and_value_changes() {
    let d = read("capture.vcd", VCD.as_bytes());
    assert_eq!(d.value("Timescale"), Some("1 ns"));
    assert_eq!(d.value("Signal / uut.clk"), Some("wire · 1 bit"));
    let expected = &[(0, 'x'), (5, '0'), (10, '1'), (15, 'z')][..];
    assert_eq!(d.samples("uut.clk"), Some(expected));
    assert_eq!(d.samples("uut.alias"), Some(expected));
    assert!(d.samples("uut.bus [3:0]").is_none());
    assert_eq!(d.value("Signal / uut.bus [3:0]"), Some("wire · 4 bits"));
    assert_eq!(d.value("uut.bus [3:0] @ 10"), Some("10xz"));
    assert_eq!(d.value("uut.alias @ 15"), Some("z"));
    assert_eq!(d.value("Recorded changes"), Some("6"));
    assert!(inspect("broken.vcd", VCD.replace("#15", "#4").as_bytes())
        .unwrap()
        .is_err());
    let changed = read("capture.vcd", VCD.replace("b10xz", "b1001").as_bytes());
    assert_eq!(changed.value("uut.bus [3:0] @ 10"), Some("1001"));
}

#[test]
fn saved_recording_uses_embedded_real_vcd_and_provenance() {
    let mut record = json!({"format":"engacademi.waveform.v1","branch":"rev/r2",
        "input":{"design":{"id":"scope", "title":"PLL"},"conditions":{"mode":"digital"}},
        "capture":{"sourceRun":"run-39","manifest":{"fullHash":"fixture-revision"},"result":{"vcd":VCD}}});
    let d = read(
        "plots/pll.eawave.json",
        &serde_json::to_vec(&record).unwrap(),
    );
    assert_eq!(d.value("Source run"), Some("run-39"));
    assert_eq!(d.value("Branch"), Some("rev/r2"));
    assert_eq!(d.value("Design"), Some("PLL"));
    assert_eq!(
        d.samples("uut.clk"),
        Some(&[(0, 'x'), (5, '0'), (10, '1'), (15, 'z')][..])
    );
    assert_eq!(d.value("uut.bus [3:0] @ 10"), Some("10xz"));
    record["input"]["conditions"]["mode"] = json!("analog");
    assert!(
        inspect("renamed.json", &serde_json::to_vec(&record).unwrap())
            .unwrap()
            .is_err()
    );
    assert!(inspect("wrong.eawave.json", b"{}").unwrap().is_err());
}

#[test]
#[ignore = "Requires a sibling website source checkout or TRUNK_WEBSITE_SOURCE"]
fn pinned_site_specimens() {
    use std::{fs, path::PathBuf};
    let dir = std::env::var_os("TRUNK_WEBSITE_SOURCE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../source"));
    let cases = [
        (
            "_front/engacademy-fe/tests/fixtures/pcbjam-rlc.kicad_pcb",
            "Layout features",
            "12",
        ),
        (
            "_front/engacademy-fe/tests/fixtures/pcb-block-0805.kicad_mod",
            "footprint/version",
            "20260206",
        ),
        (
            "_front/engacademy-fe/tests/fixtures/native-opamp.kicad_sym",
            "kicad_symbol_lib/version",
            "20231120",
        ),
        (
            "backend/tests/fixtures/native-canvas-rc.kicad_sch",
            "kicad_sch/symbol baeee8a5-9697-4029-b1e3-989c0f85b119/property Value",
            "Value 12k",
        ),
        (
            "backend/app/data/leaf_rtl/bus_mux.sv",
            "Declaration / bus_mux",
            "module",
        ),
    ];
    for (path, field, expected) in cases {
        let d = read(
            path,
            &fs::read(dir.join(path)).expect("Pinned website specimen missing"),
        );
        assert_eq!(d.value(field), Some(expected), "{path}");
    }
}
#[test]
fn electrical_structures_have_independent_expected_values() {
    let fixtures=[
      ("amplifier.cir","* RC\nR1 a 0 1k\nC1 a 0 2n\n.include models.lib\n.subckt S a b\nR1 a b 1\n+ temp=20\n.ends", "S / R1", "a b 1 temp=20"),
      ("package.lib",".model DTEST D (IS=1e-16)\n",".MODEL DTEST","DTEST D (IS=1e-16)"),
      ("gate.vhd","entity parity is\nend parity;\n", "Declaration / parity", "entity"),
      ("filter.sv","module filter(input logic clk);\nendmodule", "Declaration / filter","module"),
      ("top.gtl","%FSLAX46Y46*%\n%MOMM*%\n%ADD10C,0.250*%\nX100Y200D03*\nM02*", "Aperture D10","C,0.250"),
      ("drill.drl","M48\nMETRIC,TZ\nT01C0.8\n%\nT01\nX0040Y0050\nM30\n","Drill command 0001","T01 X0040Y0050"),
      ("data.mif","DEPTH = 256;\nWIDTH=8;\n","DEPTH","256"),
      ("mcu.hex",":020000040001F9\n:02001000ABCD76\n:00000001FF\n","Address 0x00010010 / record 1","ABCD"),
      ("filter.raw","Title: filter\nPlotname: Transient Analysis\nNo. Points: 3\nVariables:\n0 time time\n1 V(out) voltage\nBinary:\n","Variable / V(out)","voltage"),
      ("resistor.asc","Version 4\nSHEET 1 880 680\nSYMBOL res 40 80 R0\nSYMATTR InstName R1\n","Drawing 00004 · SYMATTR","InstName R1"),
    ];
    for (p, s, key, val) in fixtures {
        assert_eq!(read(p, s.as_bytes()).value(key), Some(val), "{p}");
    }
    assert!(inspect("not-electrical.asc", b".device 1\n").is_none());
    assert!(inspect("unknown.lib", b"opaque library").is_none());
    assert!(inspect("broken.hex", b":02001000ABCD00\n:00000001FF")
        .unwrap()
        .is_err());
}
#[test]
fn real_container_versions_and_firmware_headers() {
    let design = json!({"format":"engacademi.logic","version":2,"nodes":[{"id":"D","x":20,"y":30,"kind":"INPUT"}],"wires":[]});
    let d = crate::schematic::standalone_digital(&serde_json::to_vec(&design).unwrap())
        .unwrap()
        .unwrap();
    assert!(d.objects.contains_key("digital/node/D"));
    assert!(crate::schematic::standalone_digital(br#"{"format":"other"}"#).is_none());
    assert!(
        crate::schematic::standalone_digital(br#"{"format":"engacademi.logic","version":91}"#)
            .unwrap()
            .is_err()
    );
    let systems = json!({"schemaVersion":2,"id":"project","title":"Control loop","systems":{"blocks":[{"id":"gain","kind":"gain","parameters":{"gain":2.5}}],"connections":[]},"digital":{"files":[]},"analog":null,"board":null});
    assert_eq!(
        read("control.json", &serde_json::to_vec(&systems).unwrap())
            .value("Document/systems/blocks/gain/parameters/gain"),
        Some("2.5")
    );
    let mut elf = [0u8; 52];
    elf[..7].copy_from_slice(b"\x7FELF\x01\x01\x01");
    elf[18..20].copy_from_slice(&83u16.to_le_bytes());
    assert_eq!(read("blink.elf", &elf).value("Machine ID"), Some("83"));
    assert!(inspect("broken.elf", &elf[..40]).unwrap().is_err());
    let mut block = [0u8; 512];
    for (i, n) in [
        (0, 0x0A324655_u32),
        (4, 0x9E5D5157),
        (12, 0x10004000),
        (16, 256),
        (24, 1),
        (508, 0x0AB16F30),
    ] {
        block[i..i + 4].copy_from_slice(&n.to_le_bytes());
    }
    assert_eq!(
        read("blink.uf2", &block).value("Block 0"),
        Some("0x10004000 · 256 bytes")
    );
    block[200] = 7;
    assert_eq!(read("blink.uf2", &block).value("Blocks"), Some("1"));
    assert!(inspect("broken.uf2", &block[1..]).unwrap().is_err());
}
#[test]
#[ignore = "Repeat release-profile parser timing separately from structural correctness"]
fn timing_successful_board_and_trace() {
    let inputs = [
        (
            "part.kicad_pcb",
            BOARD,
            "kicad_pcb/footprint r1/at",
            "10 22 90",
        ),
        ("trace.vcd", VCD, "uut.clk @ 15", "z"),
    ];
    for (path, source, k, val) in inputs {
        for run in 1..=5 {
            let baseline = |source: &str| {
                let mut excerpt: String = source
                    .lines()
                    .take(100)
                    .map(|l| l.chars().take(240).collect::<String>())
                    .collect::<Vec<_>>()
                    .join("\n");
                if excerpt.len() < source.trim_end().len() {
                    excerpt.push_str("\n… (preview truncated)");
                }
                excerpt
            };
            let old = || {
                let start = Instant::now();
                for _ in 0..600 {
                    assert!(!black_box(baseline(black_box(source))).is_empty());
                }
                start.elapsed().as_nanos() / 600
            };
            let new = || {
                let start = Instant::now();
                for _ in 0..600 {
                    let doc = read(path, black_box(source.as_bytes()));
                    assert_eq!(doc.value(k), Some(val));
                }
                start.elapsed().as_nanos() / 600
            };
            let (first, last) = if run % 2 == 1 {
                (old(), new())
            } else {
                let last = new();
                (old(), last)
            };
            println!("{path} trial {run}: baseline excerpt {first} ns; candidate field inspection {last} ns");
        }
    }
}

#[test]
fn waveform_limits_are_explicit_and_preserve_recorded_xz() {
    let mut v = String::from("$timescale 5 ps $end\n");
    for n in 0..9 {
        v.push_str(&format!("$var wire 1 c{n} bit{n} $end\n"));
    }
    v.push_str("$enddefinitions $end\n");
    for n in 0..4100 {
        v.push_str(&format!("#{n}\n{}c0\n", if n % 2 == 0 { '1' } else { 'z' }));
    }
    v.push_str("xc8\n#18446744073709551616\n0c0");
    let doc = read("capture.vcd", v.as_bytes());
    let shown = doc.samples("bit0").unwrap();
    assert_eq!(shown.len(), 4096);
    assert_eq!(shown.last(), Some(&(4095, 'z')));
    assert!(doc.samples("bit8").is_none());
    assert!(doc.value("Timeline limit").is_some());
    assert_eq!(doc.value("Last tick"), Some("18446744073709551616"));
}
