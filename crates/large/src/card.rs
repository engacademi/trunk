//! What Git keeps of a large file: a pointer of Git LFS.
use crate::Id;
use serde::{Deserialize, Serialize};

const START: &str = "version https://git-lfs.github.com/spec/v1\n";
/// Its three lines have at least 125 bytes, and more than 1,024 are no card.
const LENGTHS: std::ops::RangeInclusive<u64> = 125..=1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Card {
    /// The SHA-256 of the contents.
    #[serde(rename = "sha256")]
    pub id: Id,
    pub size: u64,
}

impl Card {
    /// The card that these bytes are, or None for an ordinary file.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if !Self::may_be(bytes.len() as u64) {
            return None;
        }
        let (mut id, mut size) = (None, None);
        for line in bytes.strip_prefix(START.as_bytes())?.split(|&b| b == b'\n') {
            if let Some(value) = line.strip_prefix(b"oid ") {
                let digits = std::str::from_utf8(value.strip_prefix(b"sha256:")?).ok()?;
                if id.replace(Id::read(digits)?).is_some() {
                    return None;
                }
            } else if let Some(value) = line.strip_prefix(b"size ") {
                let plain = value.iter().all(u8::is_ascii_digit)
                    && (1..=18).contains(&value.len())
                    && (value[0] != b'0' || value.len() == 1);
                let number = std::str::from_utf8(value).ok()?.parse().ok();
                if size.replace(number.filter(|_| plain)?).is_some() {
                    return None;
                }
            }
        }
        Some(Self {
            id: id?,
            size: size?,
        })
    }

    /// Whether a file of this size can be a card. That rules out nearly every other one.
    pub fn may_be(size: u64) -> bool {
        LENGTHS.contains(&size)
    }

    /// The one form in which Trunk writes it, so that the same file has the same card for everybody.
    pub fn text(&self) -> String {
        format!("{START}oid sha256:{}\nsize {}\n", self.id, self.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OID: &str = "4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393";

    #[test]
    fn a_card_is_the_pointer_of_git_lfs() {
        let text = format!("{START}oid sha256:{OID}\nsize 3221225472\n");
        let card = Card::read(text.as_bytes()).unwrap();
        assert_eq!(
            (card.id.to_string(), card.size),
            (OID.into(), 3_221_225_472)
        );
        assert_eq!(card.text(), text);
        // Lines of extensions are allowed by the specification and mean nothing here.
        let more = format!("{START}ext-0-foo sha256:{OID}\noid sha256:{OID}\nsize 0\n");
        assert_eq!(Card::read(more.as_bytes()).unwrap().size, 0);
    }

    #[test]
    fn nothing_else_is_a_card() {
        let good = |oid: &str, size: &str| format!("{START}oid sha256:{oid}\nsize {size}\n");
        for text in [
            String::new(),
            START.into(),
            good(&OID.to_uppercase(), "1"),
            good(&OID[1..], "1"),
            good(OID, "01"),
            good(OID, "+1"),
            good(OID, "-1"),
            good(OID, ""),
            good(OID, "1 "),
            good(OID, "1234567890123456789"),
            good(OID, "1") + "size 2\n",
            good(OID, "1") + &format!("oid sha256:{OID}\n"),
            good(OID, "1").replace("v1\n", "v1\r\n"),
            good(OID, "1").replace("v1", "v2"),
            good(OID, "1").replace("sha256:", "md5:"),
            good(OID, "1") + &"x".repeat(1024),
            format!(" {}", good(OID, "1")),
        ] {
            assert_eq!(Card::read(text.as_bytes()), None, "{text:?}");
        }
    }
}
