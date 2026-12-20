//! Recorded electrical values and manufacturing operations. No external includes are loaded.
use super::Document;
use std::collections::{BTreeMap, BTreeSet};

fn bounded(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}
pub(super) fn vcd(source: &str) -> Result<Document, String> {
    let mut doc = Document::new("Value change dump");
    let mut words = source.split_ascii_whitespace();
    let mut scope = Vec::<String>::new();
    let mut signals = BTreeMap::<String, Vec<String>>::new();
    let mut widths = BTreeMap::<String, usize>::new();
    let mut tick = 0u128;
    let mut waveform_ids = BTreeMap::<String, Vec<usize>>::new();
    let mut waves = Vec::<(String, Vec<(u64, char)>)>::new();
    let mut timeline_limited = false;
    let mut scalar_count = 0usize;
    let mut timescale = "ticks (unspecified unit)".to_owned();
    let mut saved = 0;
    let mut total = 0usize;
    let mut declared = 0;
    let mut header = true;
    let mut seen = BTreeMap::<String, usize>::new();
    while let Some(word) = words.next() {
        if word.starts_with('$') {
            if word == "$end" {
                continue;
            }
            if matches!(word, "$dumpvars" | "$dumpall" | "$dumpon" | "$dumpoff") {
                continue;
            }
            let mut data = Vec::new();
            let mut ended = false;
            for part in words.by_ref() {
                if part == "$end" {
                    ended = true;
                    break;
                }
                if data.len() < 12 {
                    data.push(part);
                }
            }
            if !ended {
                return Err("Incomplete VCD directive.".into());
            }
            match word {
                "$scope" => {
                    if scope.len() >= 96 {
                        return Err("VCD scope limit exceeded.".into());
                    }
                    scope.push(bounded(data.get(1).ok_or("Missing VCD scope name")?, 128));
                }
                "$upscope" => {
                    scope.pop().ok_or("Unexpected VCD scope exit")?;
                }
                "$timescale" => {
                    timescale = bounded(&data.join(" "), 48);
                    doc.field("Timescale", &timescale);
                }
                "$enddefinitions" => header = false,
                "$var" => {
                    if data.len() < 4 {
                        return Err("Incomplete signal declaration.".into());
                    }
                    let width = data[1]
                        .parse::<u32>()
                        .ok()
                        .filter(|w| *w > 0 && *w <= 16384)
                        .ok_or("Invalid VCD signal width")?;
                    let leaf = bounded(&data[3..].join(" "), 180);
                    let name = if scope.is_empty() {
                        leaf
                    } else {
                        format!("{}.{leaf}", scope.join("."))
                    };
                    if declared >= 2048 {
                        return Err("VCD preview supports up to 2,048 signal declarations.".into());
                    }
                    declared += 1;
                    widths
                        .entry(data[2].to_owned())
                        .and_modify(|w| *w = (*w).min(width as usize))
                        .or_insert(width as usize);
                    if width == 1 && !matches!(data[0], "real" | "realtime" | "string") {
                        scalar_count += 1;
                        if waves.len() < 8 {
                            waveform_ids
                                .entry(data[2].to_owned())
                                .or_default()
                                .push(waves.len());
                            waves.push((name.clone(), Vec::new()));
                        }
                    }
                    signals
                        .entry(data[2].into())
                        .or_default()
                        .push(name.clone());
                    if declared <= 512 {
                        doc.field(
                            format!("Signal / {name}"),
                            format!(
                                "{} · {width} {}",
                                data[0],
                                if width == 1 { "bit" } else { "bits" }
                            ),
                        );
                    }
                }
                _ => {}
            }
            continue;
        }
        if header {
            return Err("Unexpected content before the VCD definitions end.".into());
        }
        if let Some(n) = word.strip_prefix('#') {
            let next = n.parse::<u128>().map_err(|_| "Invalid VCD timestamp")?;
            if next < tick {
                return Err("VCD timestamps are out of order.".into());
            }
            if tick != next {
                seen.clear();
            }
            tick = next;
            continue;
        }
        let first = word.as_bytes()[0].to_ascii_lowercase();
        let (value, code) = match first {
            b'0' | b'1' | b'x' | b'z' => (word.get(..1).unwrap_or(""), &word[1..]),
            b'b' | b'r' | b's' => (
                word.get(1..).unwrap_or(""),
                words.next().ok_or("Missing VCD signal code")?,
            ),
            _ => return Err("Unsupported VCD value-change record.".into()),
        };
        let names = signals
            .get(code)
            .ok_or("VCD event references an undeclared code")?;
        if first == b'b'
            && (value.is_empty()
                || value.len() > widths[code]
                || !value
                    .bytes()
                    .all(|v| matches!(v.to_ascii_lowercase(), b'0' | b'1' | b'x' | b'z')))
        {
            return Err("VCD vector exceeds its declaration or contains a nonlogic value.".into());
        }
        total += 1;
        if let Some(indices) = waveform_ids.get(code) {
            if matches!(first, b'0' | b'1' | b'x' | b'z' | b'b') {
                if value.len() != 1
                    || !matches!(
                        value.as_bytes()[0].to_ascii_lowercase(),
                        b'0' | b'1' | b'x' | b'z'
                    )
                {
                    return Err("Invalid single-bit VCD value.".into());
                }
                let state = char::from(value.as_bytes()[0].to_ascii_lowercase());
                for index in indices {
                    let samples = &mut waves[*index].1;
                    if let Ok(at) = u64::try_from(tick) {
                        if samples.len() < 4096 {
                            samples.push((at, state));
                            continue;
                        }
                    }
                    timeline_limited = true;
                }
            }
        }
        if saved < 1024 {
            let occurrence = seen.entry(code.into()).or_default();
            *occurrence += 1;
            let repeated = if *occurrence == 1 {
                String::new()
            } else {
                format!(" [{}]", occurrence)
            };
            for name in names {
                if saved == 1024 {
                    break;
                }
                doc.field(format!("{name} @ {tick}{repeated}"), bounded(value, 256));
                saved += 1;
            }
        }
    }
    if header || declared == 0 {
        return Err("No complete VCD signal definitions.".into());
    }
    doc.field("Signal declarations", declared.to_string());
    doc.field("Recorded changes", total.to_string());
    doc.field("Last tick", tick.to_string());
    if declared > 512 {
        doc.field("Declaration limit", "First 512 signal fields");
    }
    if saved == 1024 {
        doc.field(
            "Sample limit",
            "First 1,024 displayed signal values (including aliases)",
        );
    }
    if scalar_count > 8 || timeline_limited {
        doc.field(
            "Timeline limit",
            "Up to eight scalar signals, 4,096 transitions per signal and 64-bit ticks",
        );
    }
    for (name, samples) in waves {
        if !samples.is_empty() {
            doc.waveform(name, &timescale, samples);
        }
    }
    doc.excerpt(source);
    Ok(doc)
}

pub(super) fn gerber(source: &str) -> Result<Document, String> {
    let mut doc = Document::new("Gerber manufacturing layer");
    doc.excerpt(source);
    let mut exposures = 0;
    let mut op = 0;
    let mut known = false;
    for command in source.split('*') {
        let c = command.trim_matches(|c: char| c == '%' || c.is_ascii_whitespace());
        if c.is_empty() {
            continue;
        }
        if let Some(spec) = c.strip_prefix("FS") {
            doc.field("Coordinate format", bounded(spec, 120));
            known = true;
        } else if let Some(unit) = c.strip_prefix("MO") {
            doc.field("Declared units", bounded(unit, 30));
            known = true;
        } else if let Some(info) = c.strip_prefix("TF.") {
            let (key, value) = info.split_once(',').unwrap_or((info, ""));
            doc.field(
                format!("File attribute / {}", bounded(key, 120)),
                bounded(value, 180),
            );
            known = true;
        } else if let Some(spec) = c.strip_prefix("ADD") {
            let len = spec.bytes().take_while(|b| b.is_ascii_digit()).count();
            if len > 0 {
                doc.field(
                    format!("Aperture D{}", &spec[..len]),
                    bounded(&spec[len..], 180),
                );
                known = true;
            }
        } else if c == "M02" {
            known = true;
        } else if c.starts_with(['X', 'Y', 'D', 'G']) && !c.starts_with("G04") {
            if op < 1024 {
                doc.field(format!("Operation {:04}", op + 1), bounded(c, 256));
            }
            op += 1;
            if c.ends_with("D03") {
                exposures += 1;
            }
        }
    }
    if !known {
        return Err("Missing Gerber layer declarations or termination.".into());
    }
    doc.field("Recorded operations", op.to_string());
    doc.field("Explicit D03 flashes", exposures.to_string());
    if op > 1024 {
        doc.field("Operations shown", "First 1,024");
    }
    Ok(doc)
}

pub(super) fn drill(source: &str) -> Result<Document, String> {
    let mut doc = Document::new("Excellon drill");
    doc.excerpt(source);
    let mut found = false;
    let mut op = 0;
    let mut tool = "";
    for raw in source.lines() {
        let l = raw.trim();
        if l == "M48" {
            found = true;
        } else if l.starts_with("METRIC") || l.starts_with("INCH") {
            doc.field("Declared units / format", bounded(l, 120));
            found = true;
        } else if l.starts_with('T') {
            if let Some((name, def)) = l.split_once('C') {
                doc.field(format!("Tool {}", bounded(name, 40)), bounded(def, 128));
            } else {
                tool = l;
            }
        } else if l.starts_with(['X', 'Y']) {
            if op < 1024 {
                doc.field(
                    format!("Drill command {:04}", op + 1),
                    format!("{} {}", bounded(tool, 32), bounded(l, 128)),
                );
            }
            op += 1;
        }
    }
    if !found {
        return Err("No Excellon header or units declaration.".into());
    }
    doc.field("Coordinate commands", op.to_string());
    if op > 1024 {
        doc.field("Commands shown", "First 1,024");
    }
    Ok(doc)
}

pub(super) fn spice_raw(bytes: &[u8]) -> Option<Result<Document, String>> {
    let part = &bytes[..bytes.len().min(65_536)];
    let utf16 = part.starts_with(b"T\0i\0") || part.starts_with(&[0xff, 0xfe]);
    let prefix = if utf16 {
        String::from_utf16_lossy(
            &part
                .as_chunks::<2>()
                .0
                .iter()
                .map(|r| u16::from_le_bytes([r[0], r[1]]))
                .collect::<Vec<_>>(),
        )
    } else {
        String::from_utf8_lossy(part).into_owned()
    };
    let prefix = prefix.trim_start_matches('\u{feff}');
    if !prefix.starts_with("Title:") || !prefix.contains("Plotname:") {
        return None;
    }
    let mut doc = Document::new("SPICE raw results");
    let mut variable = false;
    let mut seen = BTreeSet::new();
    for line in prefix.lines() {
        let line = line.trim();
        if matches!(line, "Binary:" | "Values:") {
            doc.field("Payload", line.trim_end_matches(':'));
            break;
        }
        if line == "Variables:" {
            variable = true;
            continue;
        }
        if variable {
            let parts = line.split_ascii_whitespace().collect::<Vec<_>>();
            if parts.len() >= 3
                && parts[0].parse::<usize>().is_ok()
                && seen.len() < 1024
                && seen.insert(parts[1])
            {
                doc.field(
                    format!("Variable / {}", bounded(parts[1], 128)),
                    bounded(parts[2], 80),
                );
            }
        } else if let Some((k, v)) = line.split_once(':') {
            if matches!(
                k,
                "Title" | "Plotname" | "Flags" | "No. Variables" | "No. Points" | "Date"
            ) {
                doc.field(k, bounded(v.trim(), 180));
            }
        }
    }
    Some(Ok(doc))
}
