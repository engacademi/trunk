use super::*;
const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../validation/engineering-fixtures"
);
fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(FIXTURES).join(name)).unwrap()
}
fn read(name: &str, data: &[u8]) -> Document {
    inspect(name, data)
        .expect("specialized format")
        .expect("valid preview")
}

#[test]
fn reads_website_open_cascade_exchange_without_synthesizing_geometry() {
    let doc = read("block.STEP", &fixture("block.step"));
    assert_eq!(doc.value("Entities"), Some("350"));
    assert_eq!(doc.value("Entities / MANIFOLD_SOLID_BREP"), Some("1"));
    assert!(doc
        .value("FILE_SCHEMA")
        .unwrap()
        .contains("AUTOMOTIVE_DESIGN"));
    assert!(doc.value("FILE_DESCRIPTION").unwrap().contains("2;1"));
    let src=b"ISO-10303-21; HEADER; FILE_NAME('a; ''b''', 'date'); ENDSEC; DATA; /* ; */ #1=CIRCLE('name',#9,3.125); ENDSEC; END-ISO-10303-21;";
    assert_eq!(
        read("ring.stp", src).value("#1 / CIRCLE radius (model units)"),
        Some("3.125")
    );
    assert!(inspect("ring.stp", &src[..src.len() - 18])
        .unwrap()
        .is_err());
    assert!(inspect("unknown.step", b"old geometry").is_none());
}

#[test]
fn actual_material_native_export_reports_parameters_and_rejects_mismatched_lineage() {
    let bytes = fixture("cooling.eamat.json");
    let doc = read("renamed.json", &bytes);
    assert_eq!(doc.title, "Materials study");
    assert_eq!(doc.value("document / items / part / lowK"), Some("293.15"));
    assert_eq!(doc.value("workspace / branch"), Some("main"));
    let mut json: Value = serde_json::from_slice(&bytes).unwrap();
    json["workspace"]["lineage"] = "different".into();
    assert!(inspect("a.eamat.json", &serde_json::to_vec(&json).unwrap())
        .unwrap()
        .is_err());
    assert!(inspect("a.studies.json", b"{}").unwrap().is_err());
}

#[test]
fn real_assembly_mesh_shows_coordinates_topology_and_region_changes() {
    let bytes = fixture("coupon-mesh.json");
    let doc = read("coupon-mesh.json", &bytes);
    assert_eq!(doc.value("Nodes"), Some("44"));
    assert_eq!(doc.value("Tetrahedra"), Some("60"));
    assert_eq!(doc.value("X bounds (mm)"), Some("0 to 100"));
    assert_eq!(doc.value("Region / right / Kind"), Some("layer"));
    let mut json: Value = serde_json::from_slice(&bytes).unwrap();
    json["nodes"][0][1] = 1.5.into();
    let moved = read("changed.json", &serde_json::to_vec(&json).unwrap());
    assert_ne!(
        doc.value("Node coordinates SHA-256"),
        moved.value("Node coordinates SHA-256")
    );
    json["regions"][0]["cells"][0][2] = 99999.into();
    assert!(inspect("bad.json", &serde_json::to_vec(&json).unwrap())
        .unwrap()
        .is_err());
}

#[test]
fn native_studies_and_reports_keep_input_result_and_source_fields() {
    for (name, raw, title, field, expected) in [
        (
            "Mechanical.studies.json",
            r#"{"hash":"abc","content":{"format":"engacademi.mechanical.studies.v1","scope":"fixture","records":{"Animation":{"rpm":850}}}}"#,
            "Mechanical studies",
            "content / records / Animation / rpm",
            "850",
        ),
        (
            "decision.json",
            r#"{"format":"engacademi.material-decision","catalog":"2026-04"}"#,
            "Material decision",
            "catalog",
            "2026-04",
        ),
        (
            "assignment.json",
            r#"{"format":"engacademi.material-assignment","material":"Al"}"#,
            "Material assignment",
            "material",
            "Al",
        ),
        (
            "part.json",
            r#"{"format":"engacademi.assembly-preview","version":1,"loads":[8]}"#,
            "Assembly study",
            "loads / [0]",
            "8",
        ),
        (
            "results.json",
            r#"{"format":"engacademi.mesh-run","revision":"coupon-1"}"#,
            "Finite element mesh results",
            "revision",
            "coupon-1",
        ),
        (
            "solid.json",
            r#"{"version":"solid-grid-1","report":{"max":15}}"#,
            "Solid field study",
            "report / max",
            "15",
        ),
        (
            "renamed.json",
            r#"{"postVersion":"virtual-mm-2","report":{"travel":12}}"#,
            "Manufacturing study",
            "report / travel",
            "12",
        ),
        (
            "trajectory.json",
            r#"{"source":"Animation","frames":[{"t":2}]}"#,
            "Motion study",
            "frames / [0] / t",
            "2",
        ),
    ] {
        let doc = read(name, raw.as_bytes());
        assert_eq!(doc.title, title);
        assert_eq!(doc.value(field), Some(expected));
    }
}

#[test]
fn reads_extracted_elmer_study_inputs_and_recorded_si_probe() {
    let deck=read("case.sif",b"Header\n  Mesh DB \".\" \"rod\"\nEnd\nSimulation\n  Coordinate System = Cartesian 2D\nEnd\nMaterial 1\n  Heat Capacity = 500\nEnd\n");
    assert_eq!(deck.value("Material 1 / Heat Capacity"), Some("500"));
    assert_eq!(
        read("rod/mesh.header", b"18 8 2\n2\n404 8\n202 2\n").value("Bulk elements"),
        Some("8")
    );
    assert_eq!(
        read("rod/mesh.nodes", b"1 -1 0 0 0\n2 -1 0 0.01 0").value("Record / 2"),
        Some("-1 0 0.01 0")
    );
    let sample = read(
        "probe-4af3a21dc1ba10d5b9000012.dat",
        b"351.3 325.1 2.0 10 293.15 2.00 8.0",
    );
    assert_eq!(sample.value("Peak temperature (K)"), Some("351.3"));
    assert_eq!(
        read(
            "case.json",
            br#"{"adapter":"elmer-rod/1","steps":256,"v":{"k":12}}"#
        )
        .value("v / k"),
        Some("12")
    );
}

#[test]
fn solver_decks_result_tables_and_machine_programs_have_specific_fields() {
    let inp=read("peak.inp",b"*HEADING\n*NODE\n1,30,0,1\n2,40,0,1\n*ELEMENT, TYPE=C3D4\n8,1,2,3,4\n*BOUNDARY\nBASE,1,3\n");
    assert_eq!(inp.value("NODE / 2"), Some("40,0,1"));
    assert_eq!(inp.value("ELEMENT / TYPE / C3D4"), Some("Declared"));
    assert_eq!(inp.value("BOUNDARY / Data row 1"), Some("BASE,1,3"));
    let dat = read(
        "peak.dat",
        b" total force (fx,fy,fz) for set BASE and time  0.5\n\n 1.00  2.00  3.00\n",
    );
    assert_eq!(
        dat.value("total force (fx,fy,fz) / BASE / t=0.5 / 1"),
        Some("1.00  2.00  3.00")
    );
    assert!(inspect("generic.dat", b"tabular data for set 10").is_none());
    assert_eq!(
        read(
            "cut-virtual.gcode.txt",
            b"; sample\nG21\nG1 X0 Y4 F30\nG1 X15"
        )
        .value("Recorded X words"),
        Some("0 to 15")
    );
    assert_eq!(
        read("plate.geo", b"thickness = 10; // mm").value("Parameter / thickness"),
        Some("10")
    );
    assert_eq!(
        read("plate.msh", b"$MeshFormat\n4.1 1 8\n").value("Encoding"),
        Some("Binary")
    );
    assert_eq!(
        read("drawing.dwg", b"AC1032\x00hello").value("Format signature"),
        Some("AC1032")
    );
    assert!(inspect("drawing.dwg", b"xx1032").unwrap().is_err());
}
