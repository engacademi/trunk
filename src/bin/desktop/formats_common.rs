//! Read-only summaries of shared project assets. Container members are never extracted.
#[cfg(test)]
#[path = "../../../validation/common_checks.rs"]
mod tests;
use super::formats::Document;
use std::{collections::BTreeMap, path::Path};

fn le16(buf: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        buf.get(offset..offset + 2)?.try_into().ok()?,
    ))
}
fn le32(buf: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        buf.get(offset..offset + 4)?.try_into().ok()?,
    ))
}
fn be32(buf: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        buf.get(offset..offset + 4)?.try_into().ok()?,
    ))
}
fn be64(buf: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_be_bytes(
        buf.get(offset..offset + 8)?.try_into().ok()?,
    ))
}
fn clean(value: &[u8]) -> String {
    String::from_utf8_lossy(value)
        .chars()
        .take(210)
        .map(|c| if c.is_control() { '�' } else { c })
        .collect()
}
fn base(title: &str, b: &[u8]) -> Document {
    let mut doc = Document::new(title);
    doc.field("File bytes", b.len().to_string());
    doc
}

pub(super) fn inspect(path: &str, bytes: &[u8]) -> Option<Result<Document, String>> {
    let path = Path::new(path);
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    if matches!(
        name.as_str(),
        "dockerfile" | "makefile" | ".env" | ".gitignore"
    ) || name.starts_with(".env.")
    {
        return Some(Ok(text_or_binary("Project source", bytes)));
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if path.file_name().and_then(|s| s.to_str()).is_some_and(|n| {
        matches!(
            n.to_ascii_lowercase().as_str(),
            "mesh.header" | "mesh.nodes" | "mesh.elements" | "mesh.boundary"
        )
    }) {
        return Some(Ok(text_or_binary("Elmer mesh", bytes)));
    }
    Some(match ext.as_str() {
        "zip" | "docx" | "pptx" | "xlsx" | "3mf" => archive(&ext, bytes).ok_or_else(|| {
            "The ZIP directory is missing, inconsistent or outside the preview limits.".into()
        }),
        "json" | "ipynb" => json_document(bytes),
        "pdf" => pdf(bytes).ok_or_else(|| "Missing PDF header.".into()),
        "wav" => wave(bytes).ok_or_else(|| {
            "A supported RIFF/WAVE header and audio data chunk are required.".into()
        }),
        "mp4" | "m4a" | "mov" => mp4(bytes)
            .ok_or_else(|| "Incomplete or unsupported MPEG-4 / QuickTime container.".into()),
        "webm" | "mkv" => {
            webm(bytes).ok_or_else(|| "A WebM or Matroska container header is required.".into())
        }
        "ogg" => ogg(bytes).ok_or_else(|| "A valid first Ogg page is required.".into()),
        "mp3" => mp3(bytes).ok_or_else(|| "An MPEG audio frame or ID3 header is required.".into()),
        "otf" | "ttf" => font(bytes).ok_or_else(|| "Invalid OpenType font table directory.".into()),
        "glb" => glb(bytes)
            .ok_or_else(|| "A binary glTF 2.0 container with a JSON scene is required.".into()),
        "svg" | "html" | "xml" | "txt" | "log" | "out" | "md" | "gcode" | "sif" | "c" | "cpp"
        | "h" | "py" | "f" | "tcl" | "do" | "qpf" | "qsf" | "qip" | "sdc" | "sdf" | "sdo"
        | "opj" | "plt" | "stm" | "wrl" | "vrml" | "asc" | "asy" | "sch" | "inc" | "lib"
        | "mod" | "urdf" | "mtl" | "js" | "jsx" | "ts" | "tsx" | "cjs" | "cjsx" | "cts"
        | "ctsx" | "mjs" | "mjsx" | "mts" | "mtsx" | "cc" | "hpp" | "rs" | "go" | "java" | "kt"
        | "rb" | "sh" | "sql" | "yml" | "yaml" | "htm" | "css" | "scss" | "toml" | "ini" => {
            Ok(text_or_binary(&ext, bytes))
        }
        "wlf" | "fst" | "olb" | "dsn" | "raw" | "fft" | "dat" | "bin" => {
            Ok(text_or_binary(&ext, bytes))
        }
        _ => return None,
    })
}

fn text_or_binary(ext: &str, b: &[u8]) -> Document {
    let mut doc = base(&format!("{} artifact", ext.to_ascii_uppercase()), b);
    if let Ok(s) = std::str::from_utf8(b) {
        if !s
            .bytes()
            .any(|c| c < 32 && !matches!(c, b'\n' | b'\r' | b'\t' | 12))
        {
            let count = s.lines().count();
            doc.field("Lines", count.to_string());
            for (i, line) in s.lines().take(240).enumerate() {
                doc.field(
                    format!("Line {:04}", i + 1),
                    line.chars().take(512).collect::<String>(),
                );
            }
            if count > 240 {
                doc.field("Line coverage", format!("First 240 of {count}"));
            }
            doc.excerpt(s);
            return doc;
        }
    }
    doc.field(
        "Header bytes",
        b.iter()
            .take(16)
            .map(|v| format!("{v:02X}"))
            .collect::<Vec<_>>()
            .join(" "),
    );
    doc
}

fn json_document(b: &[u8]) -> Result<Document, String> {
    let mut doc = base("JSON document", b);
    if b.len() > 1024 * 1024 {
        doc.field(
            "Property coverage",
            "JSON exceeds the 1 MiB structural preview limit",
        );
        if let Ok(s) = std::str::from_utf8(b) {
            doc.excerpt(s);
        }
        return Ok(doc);
    }
    let value: serde_json::Value = serde_json::from_slice(b)
        .map_err(|e| format!("Invalid JSON at line {}, column {}.", e.line(), e.column()))?;
    let mut visited = 0;
    flatten(&value, "$", &mut doc, &mut visited);
    if visited >= 1024 {
        doc.field("Property coverage", "First 1,024 nodes");
    }
    Ok(doc)
}
fn flatten(v: &serde_json::Value, path: &str, doc: &mut Document, visited: &mut usize) {
    if *visited >= 1024 {
        return;
    }
    *visited += 1;
    match v {
        serde_json::Value::Object(keys) => {
            doc.field(path, format!("Object · {} keys", keys.len()));
            for (key, val) in keys {
                if *visited >= 1024 {
                    break;
                }
                // JSON Pointer escaping keeps distinct labels for keys containing a slash or a tilde.
                let k = key.replace('~', "~0").replace('/', "~1");
                if path.len() + k.len() > 500 {
                    doc.field("Property path coverage", "Long property paths omitted");
                    continue;
                }
                flatten(val, &format!("{path}/{k}"), doc, visited);
            }
        }
        serde_json::Value::Array(items) => {
            doc.field(path, format!("Array · {} entries", items.len()));
            for (i, val) in items.iter().enumerate() {
                if *visited >= 1024 {
                    break;
                }
                flatten(val, &format!("{path}/{i}"), doc, visited);
            }
        }
        serde_json::Value::String(s) => doc.field(path, s),
        scalar => doc.field(path, scalar.to_string()),
    }
}

fn archive(ext: &str, b: &[u8]) -> Option<Document> {
    let end = (b.len().saturating_sub(65557)..=b.len().checked_sub(22)?)
        .rev()
        .find(|&i| {
            b.get(i..i + 4) == Some(b"PK\x05\x06")
                && le16(b, i + 20).is_some_and(|n| i + 22 + usize::from(n) == b.len())
        })?;
    let count = usize::from(le16(b, end + 10)?);
    let mut cursor = le32(b, end + 16)? as usize;
    let directory_start = cursor;
    if le16(b, end + 4)? != 0
        || le16(b, end + 6)? != 0
        || usize::from(le16(b, end + 8)?) != count
        || count > 8192
        || cursor.checked_add(le32(b, end + 12)? as usize)? != end
    {
        return None;
    }
    let label = match ext {
        "3mf" => "3MF model package",
        "xlsx" => "Excel workbook",
        "pptx" => "PowerPoint presentation",
        "docx" => "Word document",
        _ => "ZIP archive",
    };
    let mut doc = base(label, b);
    doc.field("Archive members", count.to_string());
    let mut names = BTreeMap::<String, usize>::new();
    let mut media = 0;
    let mut sheets = 0;
    let mut slides = 0;
    let mut total = 0u64;
    let mut required = ext == "zip";
    for i in 0..count {
        if b.get(cursor..cursor + 4)? != b"PK\x01\x02" {
            return None;
        }
        let unpacked = le32(b, cursor + 24)?;
        if unpacked == u32::MAX {
            return None;
        }
        total += u64::from(unpacked);
        let length = usize::from(le16(b, cursor + 28)?);
        let extra = usize::from(le16(b, cursor + 30)?) + usize::from(le16(b, cursor + 32)?);
        let name = b.get(cursor + 46..cursor + 46 + length)?;
        let local = le32(b, cursor + 42)? as usize;
        let header = b.get(local..directory_start)?;
        if header.get(..4)? != b"PK\x03\x04" {
            return None;
        }
        let local_name = usize::from(le16(header, 26)?);
        let extra_local = usize::from(le16(header, 28)?);
        if header.get(30..30 + local_name)? != name {
            return None;
        }
        let start = 30 + local_name + extra_local;
        header.get(start..start.checked_add(le32(b, cursor + 20)? as usize)?)?;
        let crc = le32(b, cursor + 16)?;
        cursor = cursor.checked_add(46 + length + extra)?;
        if cursor > end || name.is_empty() {
            return None;
        }
        required |= (ext == "3mf" && name.starts_with(b"3D/") && name.ends_with(b".model"))
            || matches!(
                (ext, name),
                ("docx", b"word/document.xml")
                    | ("pptx", b"ppt/presentation.xml")
                    | ("xlsx", b"xl/workbook.xml")
            );
        let name = clean(name);
        media += usize::from(
            name.starts_with("word/media/")
                || name.starts_with("ppt/media/")
                || name.starts_with("xl/media/"),
        );
        sheets += usize::from(numbered_xml(&name, "xl/worksheets/sheet"));
        slides += usize::from(numbered_xml(&name, "ppt/slides/slide"));
        if i < 512 {
            let n = names.entry(name.clone()).or_default();
            *n += 1;
            let key = if *n == 1 {
                name
            } else {
                format!("{name} [entry {n}]")
            };
            doc.field(
                format!("Member · {key}"),
                format!("{unpacked} bytes · CRC32 {crc:08X}"),
            );
        }
    }
    if cursor != end || !required {
        return None;
    }
    doc.field("Declared expanded bytes", total.to_string());
    if count > 512 {
        doc.field(
            "Directory coverage",
            format!("First 512 of {count} member names"),
        );
    }
    if matches!(ext, "pptx" | "xlsx" | "docx") {
        doc.field("Embedded media parts", media.to_string());
    }
    if ext == "xlsx" {
        doc.field("Worksheet parts", sheets.to_string());
    }
    if ext == "pptx" {
        doc.field("Slide parts", slides.to_string());
    }
    Some(doc)
}
fn numbered_xml(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .and_then(|s| s.strip_suffix(".xml"))
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
}
fn pdf(b: &[u8]) -> Option<Document> {
    let start = b
        .get(..b.len().min(1024))?
        .windows(5)
        .position(|s| s == b"%PDF-")?;
    let version = b.get(start + 5..start + 8)?;
    if !version[0].is_ascii_digit() || version[1] != b'.' || !version[2].is_ascii_digit() {
        return None;
    }
    let mut d = base("PDF document", b);
    d.field("PDF version", clean(version));
    Some(d)
}
fn wave(b: &[u8]) -> Option<Document> {
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
        return None;
    }
    let end = 8usize.checked_add(le32(b, 4)? as usize)?;
    if end > b.len() {
        return None;
    }
    let mut cursor = 12;
    let mut fmt = None;
    let mut data = 0u64;
    let mut has_data = false;
    let mut chunks = 0;
    while cursor + 8 <= end {
        chunks += 1;
        if chunks > 8192 {
            return None;
        }
        let len = le32(b, cursor + 4)? as usize;
        let chunk = b.get(cursor + 8..cursor + 8 + len)?;
        match &b[cursor..cursor + 4] {
            b"fmt " => {
                fmt = Some((
                    le16(chunk, 0)?,
                    le16(chunk, 2)?,
                    le32(chunk, 4)?,
                    le32(chunk, 8)?,
                    le16(chunk, 14)?,
                ))
            }
            b"data" => {
                has_data = true;
                data += len as u64;
            }
            _ => (),
        }
        cursor += 8 + len + (len % 2);
    }
    let (kind, channels, sampling, rate, depth) = fmt?;
    if cursor != end || !has_data || channels == 0 || sampling == 0 || rate == 0 {
        return None;
    }
    let mut d = base("WAV audio", b);
    for (key, val) in [
        ("Encoding code", u32::from(kind)),
        ("Channels", u32::from(channels)),
        ("Sample rate (Hz)", sampling),
        ("Bits per sample", u32::from(depth)),
    ] {
        d.field(key, val.to_string());
    }
    d.field("Audio data bytes", data.to_string());
    d.field(
        "Duration (s)",
        format!("{:.3}", data as f64 / f64::from(rate)),
    );
    Some(d)
}
fn mp4(b: &[u8]) -> Option<Document> {
    let mut doc = base("MPEG-4 media", b);
    let mut recognized = false;
    let mut budget = 4096;
    boxes(b, &mut budget, &mut |tag, payload, budget| {
        if tag == b"ftyp" {
            doc.field("Major brand", clean(payload.get(..4)?));
            doc.field("Minor version", be32(payload, 4)?.to_string());
            recognized = true;
        } else if tag == b"moov" {
            boxes(payload, budget, &mut |tag, m, _| {
                if tag == b"mvhd" {
                    let (scale, ticks) = match m.first()? {
                        0 => (be32(m, 12)?, u64::from(be32(m, 16)?)),
                        1 => (be32(m, 20)?, be64(m, 24)?),
                        _ => return None,
                    };
                    if scale != 0 {
                        recognized = true;
                        doc.field("Movie timescale", scale.to_string());
                        if ticks != u64::MAX && (m[0] != 0 || ticks != u64::from(u32::MAX)) {
                            doc.field(
                                "Duration (s)",
                                format!("{:.3}", ticks as f64 / f64::from(scale)),
                            );
                        }
                    }
                }
                Some(())
            })?;
        }
        Some(())
    })?;
    recognized.then_some(doc)
}
fn boxes(
    mut b: &[u8],
    budget: &mut usize,
    visit: &mut impl FnMut(&[u8], &[u8], &mut usize) -> Option<()>,
) -> Option<()> {
    while !b.is_empty() {
        *budget = budget.checked_sub(1)?;
        let tag = b.get(4..8)?;
        let (offset, len) = match be32(b, 0)? {
            0 => (8, b.len()),
            1 => (16, usize::try_from(be64(b, 8)?).ok()?),
            size => (8, size as usize),
        };
        visit(tag, b.get(offset..len)?, budget)?;
        b = b.get(len..)?;
    }
    Some(())
}
fn vint(b: &[u8], id: bool) -> Option<(usize, usize)> {
    let first = *b.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || (id && len > 4) {
        return None;
    }
    let head = if id {
        first
    } else {
        first ^ (1u8 << (8 - len))
    };
    let mut n = usize::from(head);
    for x in &b.get(..len)?[1..] {
        n = n.checked_mul(256)?.checked_add(usize::from(*x))?;
    }
    Some((n, len))
}
fn webm(b: &[u8]) -> Option<Document> {
    if b.get(..4)? != b"\x1a\x45\xdf\xa3" {
        return None;
    }
    let (size, offset) = vint(b.get(4..)?, false)?;
    if size > 4096 {
        return None;
    }
    let mut p = b.get(4 + offset..4 + offset + size)?;
    let mut doc = base("Matroska media", b);
    let mut recognized = false;
    while !p.is_empty() {
        let (id, a) = vint(p, true)?;
        let (n, c) = vint(p.get(a..)?, false)?;
        let end = (a + c).checked_add(n)?;
        let v = p.get(a + c..end)?;
        if id == 0x4282 {
            recognized = matches!(v, b"webm" | b"matroska");
            doc.field("Document type", clean(v));
        }
        if id == 0x4287 && v.len() == 1 {
            doc.field("Document type version", v[0].to_string());
        }
        p = p.get(end..)?;
    }
    recognized.then_some(doc)
}
fn ogg(b: &[u8]) -> Option<Document> {
    if b.get(..4)? != b"OggS" || b[4..].first() != Some(&0) {
        return None;
    }
    let segments = usize::from(*b.get(26)?);
    let lacing = b.get(27..27 + segments)?;
    let payload = b.get(
        27 + segments..27 + segments + lacing.iter().map(|x| usize::from(*x)).sum::<usize>(),
    )?;
    let mut doc = base("Ogg media", b);
    doc.field("Stream serial", le32(b, 14)?.to_string());
    if payload.starts_with(b"OpusHead") {
        doc.field("Codec", "Opus");
        doc.field("Channels", payload.get(9)?.to_string());
    } else if payload.starts_with(b"\x01vorbis") {
        doc.field("Codec", "Vorbis");
        doc.field("Channels", payload.get(11)?.to_string());
        doc.field("Sample rate (Hz)", le32(payload, 12)?.to_string());
    }
    Some(doc)
}
fn mp3(b: &[u8]) -> Option<Document> {
    let mut doc = base("MPEG audio", b);
    let start = if b.starts_with(b"ID3") {
        let h = b.get(..10)?;
        if !matches!(h[3], 2..=4) || h[6..].iter().any(|v| v & 128 != 0) {
            return None;
        }
        let size = h[6..]
            .iter()
            .fold(0usize, |s, v| (s << 7) + usize::from(*v));
        doc.field("ID3 version", format!("2.{}.{}", h[3], h[4]));
        10 + size + usize::from(h[3] == 4 && h[5] & 0x10 != 0) * 10
    } else {
        0
    };
    let h = b.get(start..start + 4)?;
    let layer = (h[1] >> 1) & 3;
    let ver = (h[1] >> 3) & 3;
    let rate = (h[2] >> 2) & 3;
    if h[0] != 255 || h[1] & 224 != 224 || layer == 0 || ver == 1 || rate == 3 || h[2] >> 4 == 15 {
        return None;
    }
    doc.field("MPEG layer", (4 - layer).to_string());
    doc.field(
        "Sample rate (Hz)",
        ([44100, 48000, 32000][rate as usize]
            / match ver {
                0 => 4,
                2 => 2,
                _ => 1,
            })
        .to_string(),
    );
    doc.field("Channels", if h[3] >> 6 == 3 { "1" } else { "2" });
    Some(doc)
}
fn font(b: &[u8]) -> Option<Document> {
    let outline = match b.get(..4)? {
        b"OTTO" => "CFF",
        b"\x00\x01\x00\x00" | b"true" => "TrueType",
        _ => return None,
    };
    let count = usize::from(u16::from_be_bytes(b.get(4..6)?.try_into().ok()?));
    if !(1..=512).contains(&count) {
        return None;
    }
    let mut doc = base("OpenType font", b);
    doc.field("Outline format", outline);
    for t in b.get(12..12 + count * 16)?.as_chunks::<16>().0 {
        let begin = be32(t, 8)? as usize;
        let len = be32(t, 12)? as usize;
        b.get(begin..begin.checked_add(len)?)?;
        doc.field(
            format!("Font table · {}", clean(&t[..4])),
            format!("{len} bytes · {:08X}", be32(t, 4)?),
        );
    }
    Some(doc)
}
fn glb(b: &[u8]) -> Option<Document> {
    if b.get(..4)? != b"glTF"
        || le32(b, 4)? != 2
        || le32(b, 8)? as usize != b.len()
        || b.get(16..20)? != b"JSON"
    {
        return None;
    }
    let n = le32(b, 12)? as usize;
    if n > 1024 * 1024 {
        return None;
    }
    let scene: serde_json::Value = serde_json::from_slice(b.get(20..20 + n)?).ok()?;
    if scene.pointer("/asset/version")?.as_str()? != "2.0" {
        return None;
    }
    let mut doc = base("Binary glTF scene", b);
    for key in [
        "nodes",
        "scenes",
        "meshes",
        "materials",
        "animations",
        "buffers",
        "images",
        "textures",
    ] {
        if let Some(v) = scene[key].as_array() {
            doc.field(key, v.len().to_string());
        }
    }
    Some(doc)
}
