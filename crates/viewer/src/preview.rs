//! Turns the bytes of one revision into something to show.
use image::ImageReader;
use std::{io::Cursor, path::Path};

/// The largest file that is read for a preview.
pub const FILE_LIMIT: usize = 8 * 1024 * 1024;

pub enum Preview {
    Document(super::formats::Document),
    Cad(super::cad::Document),
    Objects(super::scene::Scene),
    Absent,
    Note(String),
    Text(String),
    Pixels(egui::ColorImage),
    Sheet(super::sheets::Table),
}

/// `detail` describes the file when its contents cannot be shown.
pub fn decode(path: &str, detail: &str, bytes: &[u8]) -> Result<Preview, String> {
    let extension = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if super::cad::supported(path) {
        return super::cad::parse(path, bytes).map(Preview::Cad);
    }
    if extension == "json" {
        if let Some(scene) = super::schematic::standalone_digital(bytes) {
            return scene.map(Preview::Objects);
        }
    }
    if matches!(extension.as_str(), "kicad_sch" | "kicad_pcb") {
        return kicad(&extension, bytes).map(Preview::Objects);
    }
    if super::scene::priority(path) < 2 {
        match super::scene::parse(path, bytes) {
            Ok(scene) => return Ok(Preview::Objects(scene)),
            Err(message) if extension == "stl" => {
                if let Some(doc) = super::formats::inspect(path, bytes) {
                    return doc.map(Preview::Document);
                }
                if !bytes.contains(&0) {
                    if let Ok(source) = std::str::from_utf8(bytes) {
                        if !source
                            .trim_start()
                            .get(..5)
                            .is_some_and(|start| start.eq_ignore_ascii_case("solid"))
                            && !source
                                .chars()
                                .any(|ch| ch.is_control() && !ch.is_whitespace())
                        {
                            let mut doc = super::formats::Document::new("Stimulus source");
                            doc.field("Lines", source.lines().count().to_string());
                            return Ok(Preview::Document(doc));
                        }
                    }
                }
                return Err(message);
            }
            Err(message) => return Err(message),
        }
    }
    if raster_format(path) {
        let mut reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let image = reader
            .decode()
            .map_err(|e| format!("Image preview unavailable: {e}"))?;
        let image = if image.width() > 800 || image.height() > 560 {
            image.thumbnail(800, 560)
        } else {
            image
        }
        .into_rgba8();
        return Ok(Preview::Pixels(egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            &image,
        )));
    }
    if table_format(path) {
        if bytes.contains(&0) {
            return Ok(Preview::Note(
                "CSV encoding unsupported. Export as UTF-8.".into(),
            ));
        }
        return if extension == "tsv" {
            super::sheets::parse_delimited(bytes, b'\t')
        } else {
            super::sheets::parse(bytes)
        }
        .map(Preview::Sheet);
    }
    if let Some(doc) = super::formats::inspect(path, bytes) {
        return doc.map(Preview::Document);
    }
    if !bytes.contains(&0) {
        if let Ok(text) = std::str::from_utf8(bytes) {
            let mut excerpt: String = text
                .lines()
                .take(100)
                .map(|l| l.chars().take(240).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n");
            if excerpt.len() < text.trim_end().len() {
                excerpt.push_str("\n… (preview truncated)");
            }
            return Ok(Preview::Text(excerpt));
        }
    }
    Ok(Preview::Note(format!("{detail}\nBinary artifact")))
}

/// Schematics and boards of KiCad 6 and later, as KiCad shows them.
fn kicad(extension: &str, bytes: &[u8]) -> Result<super::scene::Scene, String> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| "This KiCad file is not text, so it is damaged.")?;
    let roots = super::sexpr::parse(text)?;
    let root = roots
        .first()
        .and_then(super::sexpr::Term::list)
        .unwrap_or_default();
    let scene = match (extension, super::sexpr::tag(root)) {
        ("kicad_sch", "kicad_sch") => super::kicad_schematic::read(root)?,
        ("kicad_pcb", "kicad_pcb") => super::kicad_board::read(root)?.0,
        _ => {
            return Err(
                "This is not a file of KiCad 6 or later. Open it in KiCad and save it once.".into(),
            )
        }
    };
    Ok(scene)
}

pub fn raster_format(path: &str) -> bool {
    let extension = Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "ppm" | "gif" | "bmp"
    )
}

pub fn table_format(path: &str) -> bool {
    matches!(
        Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("csv" | "tsv")
    )
}
