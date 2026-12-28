//! What a design can hold, and the types each person can choose for it.
use serde::{Deserialize, Deserializer, Serialize};
use std::{collections::BTreeMap, fmt, str::FromStr, sync::LazyLock};

/// The same file as `backend/app/trunk/file_types.json` on the website.
const LIST: &str = include_str!("../file_types.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Circuit,
    Board,
    Drawing,
    Model,
    Code,
    Results,
    Study,
}

/// What happens to an edit made in the other program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Back {
    /// The design holds these very bytes.
    Exact,
    /// The change is merged into the design. What the other program cannot express stays.
    Merged,
    /// The file takes the place of something richer. A person has to agree first.
    Replaces,
    /// Made for viewing or printing. Edits are not saved.
    Copy,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Type {
    pub id: &'static str,
    pub label: &'static str,
    pub ending: &'static str,
    pub back: Back,
    pub hint: &'static str,
}

#[derive(Deserialize)]
struct Row {
    id: Kind,
    label: &'static str,
    types: Vec<Type>,
}

static ROWS: LazyLock<Vec<Row>> =
    LazyLock::new(|| serde_json::from_str(LIST).expect("file_types.json is checked by a test"));

fn row(kind: Kind) -> &'static Row {
    ROWS.iter()
        .find(|row| row.id == kind)
        .expect("file_types.json lists every kind")
}

/// The types a kind can be written as. The first one is the default.
pub fn types(kind: Kind) -> &'static [Type] {
    &row(kind).types
}

/// The Eng Academi file itself, offered for every kind.
pub const LIGHT: &str = "light";

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Circuit,
        Kind::Board,
        Kind::Drawing,
        Kind::Model,
        Kind::Code,
        Kind::Results,
        Kind::Study,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Kind::Circuit => "circuit",
            Kind::Board => "board",
            Kind::Drawing => "drawing",
            Kind::Model => "model",
            Kind::Code => "code",
            Kind::Results => "results",
            Kind::Study => "study",
        }
    }
    pub fn label(self) -> &'static str {
        row(self).label
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.id())
    }
}

impl FromStr for Kind {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        Kind::ALL
            .into_iter()
            .find(|kind| kind.id() == text)
            .ok_or_else(|| {
                let known: Vec<_> = Kind::ALL.iter().map(|kind| kind.id()).collect();
                format!("Trunk knows {}, not “{text}”.", known.join(", "))
            })
    }
}

/// The types one person picked. A kind that is missing uses the default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Choices(BTreeMap<Kind, String>);

impl Choices {
    pub fn get(&self, kind: Kind) -> &str {
        self.0.get(&kind).map_or(types(kind)[0].id, String::as_str)
    }
    pub fn set(&mut self, kind: Kind, id: &str) -> Result<(), String> {
        let offered = types(kind);
        if !offered.iter().any(|t| t.id == id) {
            let ids: Vec<_> = offered.iter().map(|t| t.id).collect();
            return Err(format!(
                "“{id}” is not a type for {kind}. Choose {}.",
                ids.join(", ")
            ));
        }
        self.0.insert(kind, id.into());
        Ok(())
    }
    pub(crate) fn light(&self, kind: Kind) -> bool {
        self.get(kind) == LIGHT
    }
}

/// A newer server may offer kinds and types this version does not know. They count as not chosen.
impl<'de> Deserialize<'de> for Choices {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let mut choices = Choices::default();
        for (kind, id) in BTreeMap::<String, String>::deserialize(from)? {
            if let Ok(kind) = kind.parse() {
                let _ = choices.set(kind, &id);
            }
        }
        Ok(choices)
    }
}
