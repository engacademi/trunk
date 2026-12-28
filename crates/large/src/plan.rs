//! How a file is put together from pieces in boxes.
use crate::{boxes::check, cut::MOST, Card, Error, Id, Result, PIECE};
use std::sync::LazyLock;

pub(crate) const START: &[u8; 12] = b"TRUNKPLN\x01\0\0\0";
const LINE: usize = 48;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub card: Card,
    pub boxes: Vec<Id>,
    /// In the order of the file.
    pub pieces: Vec<Piece>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    /// The place of its box in the list of the plan.
    pub in_box: u32,
    pub offset: u32,
    pub stored: u32,
    pub length: u32,
    pub id: Id,
}

impl Plan {
    /// The room that the file takes on a disk. Zeros take none.
    pub fn room(&self) -> u64 {
        static ZEROS: LazyLock<Id> = LazyLock::new(|| Id::of(&vec![0; MOST]));
        let filled = self.pieces.iter().filter(|piece| piece.id != *ZEROS);
        filled.map(|piece| u64::from(piece.length)).sum()
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(60 + self.boxes.len() * 32 + self.pieces.len() * LINE);
        bytes.extend(START);
        bytes.extend(self.card.id.0);
        bytes.extend(self.card.size.to_le_bytes());
        bytes.extend((self.boxes.len() as u32).to_le_bytes());
        self.boxes.iter().for_each(|id| bytes.extend(id.0));
        bytes.extend((self.pieces.len() as u32).to_le_bytes());
        for piece in &self.pieces {
            for number in [piece.in_box, piece.offset, piece.stored, piece.length] {
                bytes.extend(number.to_le_bytes());
            }
            bytes.extend(piece.id.0);
        }
        bytes
    }

    /// Every number is checked against the others, and the pieces have to add up to the size of the file.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        if !bytes.starts_with(&START[..8]) || bytes.len() > PIECE {
            return Err(Error::Damaged);
        }
        if !bytes.starts_with(START) {
            return Err(Error::Newer);
        }
        let mut rest = &bytes[START.len()..];
        let mut take = |count: usize| {
            let (found, after) = rest.split_at_checked(count).ok_or(Error::Damaged)?;
            rest = after;
            Ok::<_, Error>(found)
        };
        let card = Card {
            id: id(take(32)?),
            size: u64::from_le_bytes(take(8)?.try_into().expect("8 bytes")),
        };
        // Both lists have to be in these bytes, which is known before there is room made for them.
        let count = number(take(4)?) as usize;
        let (ids, _) = take(count.saturating_mul(32))?.as_chunks();
        let boxes: Vec<Id> = ids.iter().map(|id| Id(*id)).collect();
        let count = number(take(4)?) as usize;
        let lines = take(count.saturating_mul(LINE))?;
        if !rest.is_empty() {
            return Err(Error::Damaged);
        }
        let mut pieces = Vec::with_capacity(count);
        let mut size = 0;
        for line in lines.as_chunks::<LINE>().0 {
            let piece = Piece {
                in_box: number(line),
                offset: number(&line[4..]),
                stored: number(&line[8..]),
                length: number(&line[12..]),
                id: id(&line[16..]),
            };
            check(piece.offset, piece.stored, piece.length)?;
            if piece.in_box as usize >= boxes.len() {
                return Err(Error::Damaged);
            }
            size += u64::from(piece.length);
            pieces.push(piece);
        }
        if size != card.size {
            return Err(Error::Damaged);
        }
        Ok(Self {
            card,
            boxes,
            pieces,
        })
    }

    /// Unpack a plan as a box keeps it. Whoever tells where a plan is does not tell how long it is unpacked.
    pub fn unpack(stored: &[u8]) -> Result<Self> {
        if stored.starts_with(&START[..8]) {
            return Self::read(stored);
        }
        let bytes = zstd::bulk::decompress(stored, PIECE).map_err(|_| Error::Damaged)?;
        Self::read(&bytes)
    }
}

fn number(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().expect("4 bytes"))
}

fn id(bytes: &[u8]) -> Id {
    Id(bytes[..32].try_into().expect("32 bytes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Plan {
        let piece = |in_box, offset, stored, length| Piece {
            in_box,
            offset,
            stored,
            length,
            id: Id::of(&[in_box as u8]),
        };
        Plan {
            card: Card {
                id: Id::of(b"a file"),
                size: 300_000,
            },
            boxes: vec![Id::of(b"one"), Id::of(b"two")],
            pieces: vec![piece(0, 28, 50, 100_000), piece(1, 700, 200_000, 200_000)],
        }
    }

    #[test]
    fn a_plan_comes_back_as_it_was() {
        let plan = plan();
        let bytes = plan.bytes();
        assert_eq!(bytes.len(), 12 + 32 + 8 + 4 + 64 + 4 + 96);
        assert_eq!(Plan::read(&bytes).unwrap(), plan);
        assert_eq!(Plan::unpack(&bytes).unwrap(), plan);
        assert_eq!(
            Plan::unpack(&zstd::bulk::compress(&bytes, 1).unwrap()).unwrap(),
            plan
        );
    }

    #[test]
    fn a_plan_that_does_not_add_up_is_refused() {
        let good = plan();
        let broken = |change: &dyn Fn(&mut Plan)| {
            let mut plan = good.clone();
            change(&mut plan);
            Plan::read(&plan.bytes()).unwrap_err()
        };
        let mut size = good.clone();
        size.card.size += 1;
        assert!(matches!(Plan::read(&size.bytes()), Err(Error::Damaged)));
        for error in [
            broken(&|p| p.pieces[1].in_box = 2),
            broken(&|p| p.pieces[0].offset = 27),
            broken(&|p| p.pieces[0].offset = u32::MAX),
            broken(&|p| p.pieces[0].stored = 0),
            broken(&|p| p.pieces[0].stored = 100_001),
            broken(&|p| (p.pieces[0].length, p.pieces[0].stored) = (1 << 23, 1 << 23)),
            broken(&|p| p.pieces[1].offset = (crate::BOX - 200_000) as u32),
        ] {
            assert!(matches!(error, Error::Damaged), "{error:?}");
        }
        assert!(matches!(
            broken(&|p| p.pieces[0].stored |= 1 << 24),
            Error::Newer
        ));
        let bytes = good.bytes();
        for (at, value) in [(8, 2), (9, 1), (11, 1)] {
            let mut bytes = bytes.clone();
            bytes[at] = value;
            assert!(matches!(Plan::read(&bytes), Err(Error::Newer)));
        }
        for end in 0..bytes.len() {
            assert!(Plan::read(&bytes[..end]).is_err(), "cut after {end} bytes");
        }
        // Counts that would need more memory than there is.
        for at in [52, 120] {
            let mut bytes = bytes.clone();
            bytes[at..at + 4].copy_from_slice(&[255; 4]);
            assert!(matches!(Plan::read(&bytes), Err(Error::Damaged)));
        }
    }

    #[test]
    fn a_plan_never_unpacks_into_more_than_it_may() {
        let bomb = zstd::bulk::compress(&vec![0; 64 << 20], 1).unwrap();
        assert!(bomb.len() < 10_000);
        assert!(matches!(Plan::unpack(&bomb), Err(Error::Damaged)));
    }
}
