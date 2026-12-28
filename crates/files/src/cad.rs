//! Drawings and 3D models. `.eacad.json` holds a DXF or DWG, a SolidCraft design, or both, as they were saved.
use crate::{
    dxf,
    json::{self, Key},
    names::Names,
    Back, Edit, Kind, Made, Place, Problem,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use sha2::{Digest, Sha256};

/// The website opens drawings and models up to this size, together.
const LARGEST: usize = 3 * 1024 * 1024;

pub struct Cad {
    /// A revision wraps the design, which wraps the drawing and the model.
    revision: bool,
    /// The text that holds the drawing and the model by name. `None` when the revision is just a drawing.
    design: Option<Vec<u8>>,
    pub drawing: Option<Drawing>,
    pub model: Option<String>,
}

pub struct Drawing {
    pub bytes: Vec<u8>,
    /// `dxf` or `dwg`.
    pub ending: &'static str,
}

fn decode(text: &[u8], path: &[Key]) -> Option<Vec<u8>> {
    STANDARD.decode(json::string(text, path)?).ok()
}

fn drawing(text: &[u8], path: &[Key]) -> Option<Drawing> {
    let name = json::string(text, &[path, &["name".into()]].concat())?.to_ascii_lowercase();
    let ending = ["dxf", "dwg"]
        .into_iter()
        .find(|ending| name.ends_with(&format!(".{ending}")))?;
    Some(Drawing {
        bytes: decode(text, &[path, &["data".into()]].concat())?,
        ending,
    })
}

pub fn read(master: &[u8]) -> Result<Cad, String> {
    let damaged = || "This CAD file is damaged.".to_string();
    let revision = json::find(master, &["schema".into()]).is_some();
    let design = if revision {
        let name = json::string(master, &["drawing".into(), "name".into()]).ok_or_else(damaged)?;
        if !name.to_ascii_lowercase().ends_with(".eadesign.json") {
            let drawing = drawing(master, &["drawing".into()]).ok_or_else(damaged)?;
            return Ok(Cad {
                revision,
                design: None,
                drawing: Some(drawing),
                model: None,
            });
        }
        decode(master, &["drawing".into(), "data".into()]).ok_or_else(damaged)?
    } else {
        master.to_vec()
    };
    let format = json::string(&design, &["format".into()]);
    if !json::valid(&design) || format.as_deref() != Some("engacademi.design/1") {
        return Err(damaged());
    }
    let cad = Cad {
        revision,
        drawing: drawing(&design, &["drawing".into()]),
        model: json::string(&design, &["model".into(), "text".into()]),
        design: Some(design),
    };
    if cad.drawing.is_none() && cad.model.is_none() {
        return Err(damaged());
    }
    Ok(cad)
}

impl Cad {
    /// Puts a drawing or a model in the place of the one before.
    pub fn put(
        &mut self,
        master: &mut Vec<u8>,
        kind: Kind,
        bytes: &[u8],
        edit: &Edit,
    ) -> Result<(), Problem> {
        let whole = match (&mut self.design, kind) {
            (Some(design), Kind::Drawing) => {
                json::put(
                    design,
                    &["drawing".into(), "data".into()],
                    &json::quoted(&STANDARD.encode(bytes)),
                );
                design.clone()
            }
            (Some(design), _) => {
                let text = std::str::from_utf8(bytes)
                    .map_err(|_| edit.problem("is not a complete SolidCraft design"))?;
                json::put(
                    design,
                    &["model".into(), "text".into()],
                    &json::quoted(text),
                );
                design.clone()
            }
            (None, _) => bytes.to_vec(),
        };
        if whole.is_empty() || whole.len() > LARGEST {
            return Err(edit.problem("is too large. Eng Academi keeps CAD designs up to 3 MB"));
        }
        if !self.revision {
            *master = whole;
            return Ok(());
        }
        let digest: String = Sha256::digest(&whole)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        json::put(
            master,
            &["drawing".into(), "data".into()],
            &json::quoted(&STANDARD.encode(&whole)),
        );
        json::put(master, &["sha256".into()], &json::quoted(&digest));
        Ok(())
    }
}

pub fn write_drawing(stem: &str, cad: &Cad, names: &mut Names) -> Option<Made> {
    let drawing = cad.drawing.as_ref()?;
    Some(Made {
        name: names.claim(&format!("{stem}.{}", drawing.ending))?,
        bytes: Some(drawing.bytes.clone()),
        back: Back::Exact,
        place: Place::Drawing,
    })
}

pub fn back_drawing(cad: &mut Cad, master: &mut Vec<u8>, edit: &Edit) -> Result<(), Problem> {
    let now = edit.now.ok_or_else(|| edit.gone())?;
    let Some(was) = &cad.drawing else {
        return Ok(());
    };
    let text = was.ending == "dxf" && !now.starts_with(b"AutoCAD Binary DXF");
    let meaning = if text { dxf::meaning(now) } else { None };
    if text && meaning.is_none() || was.ending == "dwg" && !now.starts_with(b"AC10") {
        return Err(edit.problem("is not a complete drawing"));
    }
    if text && dxf::meaning(&was.bytes) == meaning {
        return Ok(());
    }
    cad.put(master, Kind::Drawing, now, edit)
}
