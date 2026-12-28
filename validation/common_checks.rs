use super::*;

fn stored_zip(names: &[&str]) -> Vec<u8> {
    let mut data = vec![];
    let mut directory = vec![];
    for name in names {
        let offset = data.len() as u32;
        let length = name.len() as u16;
        let mut local = [0u8; 30];
        local[..4].copy_from_slice(b"PK\x03\x04");
        local[4..6].copy_from_slice(&20u16.to_le_bytes());
        local[26..28].copy_from_slice(&length.to_le_bytes());
        data.extend(local);
        data.extend(name.as_bytes());
        let mut entry = [0u8; 46];
        entry[..4].copy_from_slice(b"PK\x01\x02");
        entry[6..8].copy_from_slice(&20u16.to_le_bytes());
        entry[28..30].copy_from_slice(&length.to_le_bytes());
        entry[42..46].copy_from_slice(&offset.to_le_bytes());
        directory.extend(entry);
        directory.extend(name.as_bytes());
    }
    let offset = data.len() as u32;
    let size = directory.len() as u32;
    data.extend(directory);
    let mut end = [0u8; 22];
    end[..4].copy_from_slice(b"PK\x05\x06");
    end[8..10].copy_from_slice(&(names.len() as u16).to_le_bytes());
    end[10..12].copy_from_slice(&(names.len() as u16).to_le_bytes());
    end[12..16].copy_from_slice(&size.to_le_bytes());
    end[16..20].copy_from_slice(&offset.to_le_bytes());
    data.extend(end);
    data
}

#[test]
fn inspects_container_records_without_unpacking() {
    let bytes = stored_zip(&[
        "xl/workbook.xml",
        "xl/worksheets/sheet1.xml",
        "xl/worksheets/sheet2.xml",
        "xl/media/pic.png",
    ]);
    let doc = archive("xlsx", &bytes).unwrap();
    assert_eq!(doc.value("Worksheet parts"), Some("2"));
    assert_eq!(doc.value("Embedded media parts"), Some("1"));
    assert_eq!(
        doc.value("Member · xl/workbook.xml"),
        Some("0 bytes · CRC32 00000000")
    );
    assert!(archive("docx", &bytes).is_none());
    assert!(archive("zip", &bytes[..bytes.len() - 2]).is_none());
    let mut broken = bytes.clone();
    broken[0] = 0;
    assert!(archive("zip", &broken).is_none());
    let doc = archive("zip", &stored_zip(&vec!["safe.txt"; 530])).unwrap();
    assert_eq!(doc.value("Archive members"), Some("530"));
    assert_eq!(
        doc.value("Directory coverage"),
        Some("First 512 of 530 member names")
    );
}

#[test]
fn structural_json_uses_unambiguous_paths_and_reports_limits() {
    let d = json_document(br#"{"a/b":[4,9],"a":{"b":true},"empty":[]}"#).unwrap();
    assert_eq!(d.value("$/a~1b/1"), Some("9"));
    assert_eq!(d.value("$/a/b"), Some("true"));
    assert_eq!(d.value("$/empty"), Some("Array · 0 entries"));
    assert!(json_document(b"{x}").is_err());
    let d = json_document(&serde_json::to_vec(&vec![5; 2000]).unwrap()).unwrap();
    assert_eq!(d.value("Property coverage"), Some("First 1,024 nodes"));
}

#[test]
fn reads_media_values_and_rejects_truncation() {
    let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    wav.extend(8000u32.to_le_bytes());
    wav.extend(16000u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data\x02\0\0\0\0\0");
    let w = wave(&wav).unwrap();
    assert_eq!(w.value("Sample rate (Hz)"), Some("8000"));
    assert_eq!(w.value("Bits per sample"), Some("16"));
    assert!(wave(&wav[..33]).is_none());
    let m = mp3(&[255, 251, 144, 0]).unwrap();
    assert_eq!(m.value("Sample rate (Hz)"), Some("44100"));
    assert!(mp3(b"ID3").is_none());
    let m = mp4(b"\0\0\0\x10ftypisom\0\0\0\x02").unwrap();
    assert_eq!(m.value("Major brand"), Some("isom"));
    assert!(mp4(b"\0\0\0\x20ftypisom").is_none());
    let webm = webm(b"\x1a\x45\xdf\xa3\x87\x42\x82\x84webm").unwrap();
    assert_eq!(webm.value("Document type"), Some("webm"));
    assert_eq!(
        pdf(b"%PDF-1.7\n").unwrap().value("PDF version"),
        Some("1.7")
    );
    assert!(pdf(b"renamed.txt").is_none());
    assert!(font(include_bytes!("../assets/brand/Podkova.ttf"))
        .unwrap()
        .value("Font table · cmap")
        .is_some());
}

#[test]
fn every_listed_pattern_has_a_desktop_review_route() {
    let mut reviewed = std::collections::BTreeSet::new();
    let mut missing = Vec::new();
    let catalog = include_str!("../research/website-formats.tsv")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.starts_with("space\t"))
        .filter_map(|line| line.split('\t').nth(1));
    for pattern in catalog {
        if !reviewed.insert(pattern) {
            continue;
        }
        let file = if matches!(pattern, ".env" | ".gitignore") {
            pattern.to_owned()
        } else if pattern == ".env.*" {
            ".env.test".into()
        } else if pattern.starts_with('.') {
            format!("design{}", pattern.replace("<number>", "31"))
        } else {
            pattern.to_owned()
        };
        let fixture: &[u8] = if file.ends_with(".stp") || file.ends_with(".step") {
            b"ISO-10303-21;\nDATA;\n#1=CARTESIAN_POINT('',(0.,0.,0.));\nENDSEC;\nEND-ISO-10303-21;"
        } else {
            b"{}"
        };
        let known = super::super::cad::supported(&file)
            || super::super::scene::priority(&file) < 2
            || super::super::preview::table_format(&file)
            || super::super::preview::raster_format(&file)
            || super::super::formats::inspect(&file, fixture).is_some();
        if !known {
            missing.push(pattern);
        }
    }
    assert!(reviewed.len() >= 100);
    assert!(
        missing.is_empty(),
        "No desktop review handler for {missing:?}"
    );
}
