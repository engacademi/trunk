//! Describing one version of a file as a change of another, in Git's delta format.
//! Every 16 bytes of the old version are indexed by a hash. The new version is read once with a rolling hash.

const BLOCK: usize = 16;
const FACTOR: u32 = 0x01000193;
/// FACTOR to the power of BLOCK, to take the oldest byte out of the rolling hash.
const LEAVING: u32 = {
    let (mut power, mut n) = (1u32, 0);
    while n < BLOCK {
        power = power.wrapping_mul(FACTOR);
        n += 1;
    }
    power
};

/// None when the change would be longer than `limit`, so a full copy is better.
pub(crate) fn encode(base: &[u8], target: &[u8], limit: usize) -> Option<Vec<u8>> {
    if base.len() < BLOCK || base.len() > u32::MAX as usize {
        return None;
    }
    let bits = (base.len() / BLOCK)
        .next_power_of_two()
        .trailing_zeros()
        .clamp(8, 26)
        + 1;
    let slot = |hash: u32| (hash.wrapping_mul(0x9E37_79B1) >> (32 - bits)) as usize;
    // Zero is an empty slot, so offsets are stored plus one. The first of equal blocks wins: runs then copy furthest.
    let mut table = vec![0u32; 1 << bits];
    for (number, block) in base.as_chunks::<BLOCK>().0.iter().enumerate() {
        let entry = &mut table[slot(hash(block))];
        if *entry == 0 {
            *entry = (number * BLOCK) as u32 + 1;
        }
    }

    let mut out = Vec::new();
    length(&mut out, base.len());
    length(&mut out, target.len());
    let (mut start, mut at) = (0, 0); // the literal bytes start..at are not written yet
    let mut rolling = target.get(..BLOCK).map_or(0, hash);
    while at + BLOCK <= target.len() {
        let found = table[slot(rolling)] as usize;
        if found > 0 && base[found - 1..found - 1 + BLOCK] == target[at..at + BLOCK] {
            let from = found - 1;
            let back = base[..from]
                .iter()
                .rev()
                .zip(target[start..at].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            let ahead = same(&base[from + BLOCK..], &target[at + BLOCK..]);
            literal(&mut out, &target[start..at - back]);
            copy(&mut out, from - back, back + BLOCK + ahead);
            at += BLOCK + ahead;
            start = at;
            rolling = target.get(at..at + BLOCK).map_or(0, hash);
        } else {
            if let Some(&next) = target.get(at + BLOCK) {
                rolling = rolling
                    .wrapping_mul(FACTOR)
                    .wrapping_add(u32::from(next))
                    .wrapping_sub(u32::from(target[at]).wrapping_mul(LEAVING));
            }
            at += 1;
        }
        if out.len() + (at - start) > limit {
            return None;
        }
    }
    literal(&mut out, &target[start..]);
    (out.len() <= limit).then_some(out)
}

fn hash(block: &[u8]) -> u32 {
    block.iter().fold(0, |h: u32, &b| {
        h.wrapping_mul(FACTOR).wrapping_add(u32::from(b))
    })
}

fn same(a: &[u8], b: &[u8]) -> usize {
    let words = a
        .as_chunks::<32>()
        .0
        .iter()
        .zip(b.as_chunks::<32>().0)
        .take_while(|(a, b)| a == b)
        .count()
        * 32;
    words
        + a[words..]
            .iter()
            .zip(&b[words..])
            .take_while(|(a, b)| a == b)
            .count()
}

fn length(out: &mut Vec<u8>, mut n: usize) {
    while n > 127 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

fn literal(out: &mut Vec<u8>, bytes: &[u8]) {
    for part in bytes.chunks(127) {
        out.push(part.len() as u8);
        out.extend_from_slice(part);
    }
}

/// One byte says which of the four offset bytes and two size bytes follow. A size of 64 KiB is written as none.
fn copy(out: &mut Vec<u8>, mut offset: usize, mut size: usize) {
    while size > 0 {
        let part = size.min(0x10000);
        let at = out.len();
        out.push(128);
        let fields = [
            offset,
            offset >> 8,
            offset >> 16,
            offset >> 24,
            part,
            part >> 8,
        ];
        for (bit, byte) in fields.into_iter().map(|field| field as u8).enumerate() {
            if byte != 0 {
                out[at] |= 1 << bit;
                out.push(byte);
            }
        }
        offset += part;
        size -= part;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(base: &[u8], delta: &[u8]) -> Vec<u8> {
        let mut at = 0;
        let mut next = || {
            at += 1;
            delta[at - 1]
        };
        let number = |next: &mut dyn FnMut() -> u8| {
            let (mut n, mut shift) = (0usize, 0);
            loop {
                let byte = next();
                n |= usize::from(byte & 127) << shift;
                shift += 7;
                if byte < 128 {
                    return n;
                }
            }
        };
        assert_eq!(number(&mut next), base.len());
        let size = number(&mut next);
        let mut out = Vec::new();
        while out.len() < size {
            let op = next();
            if op < 128 {
                assert!(op > 0);
                (0..op).for_each(|_| out.push(next()));
            } else {
                let mut field = |bits: std::ops::Range<u32>, first: u32| {
                    bits.map(|bit| {
                        if op & (1 << bit) != 0 {
                            usize::from(next()) << (8 * (bit - first))
                        } else {
                            0
                        }
                    })
                    .sum::<usize>()
                };
                let offset = field(0..4, 0);
                let len = field(4..7, 4);
                out.extend_from_slice(&base[offset..offset + if len == 0 { 0x10000 } else { len }]);
            }
        }
        out
    }

    #[test]
    fn deltas_rebuild_the_new_version() {
        let mut state = 7u64;
        let mut random = move |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 9) as usize % n
        };
        for case in 0..400 {
            let kinds = 1 + random(255);
            let base: Vec<u8> = (0..random(if case % 20 == 0 { 300_000 } else { 3_000 }))
                .map(|_| random(kinds) as u8)
                .collect();
            let mut target = base.clone();
            for _ in 0..random(8) {
                let at = random(target.len() + 1);
                match random(4) {
                    0 => drop(target.drain(at..(at + random(500)).min(target.len()))),
                    1 => drop(target.splice(at..at, (0..random(300)).map(|_| random(kinds) as u8))),
                    2 => target.extend_from_within(..at),
                    _ => {
                        let by = at.min(target.len().saturating_sub(1));
                        target.rotate_left(by);
                    }
                }
            }
            if let Some(delta) = encode(&base, &target, usize::MAX) {
                assert!(apply(&base, &delta) == target, "case {case}");
            } else {
                assert!(base.len() < BLOCK);
            }
        }
    }

    #[test]
    fn a_small_edit_is_small_and_unrelated_data_is_refused() {
        let table: Vec<u8> = (0..20_000)
            .flat_map(|n| format!("{n},{}\n", n * 7 % 1000).into_bytes())
            .collect();
        let mut edited = table.clone();
        edited[90_000..90_005].copy_from_slice(b"99999");
        assert!(encode(&table, &edited, usize::MAX).unwrap().len() < 60);
        assert_eq!(encode(&table, &vec![7; 100_000], 50_000), None);
        let run = vec![0u8; 1 << 20];
        assert!(encode(&run, &run, usize::MAX).unwrap().len() < 100);
    }
}
