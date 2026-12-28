//! Cutting a file where its contents say so.
//!
//! A number rolls over the bytes, and a piece ends where its upper bits are zero. They depend on the last 64 bytes
//! alone and not on where those stand in the file: an insertion moves the cuts near it and leaves all others. This is
//! FastCDC (Xia and others, USENIX ATC 2016) with its two levels, which keep most pieces near the usual size.

/// Every writer has to cut in the same way, or two versions of a file share nothing. A reader does not care.
pub const LEAST: usize = 64 * 1024;
pub const USUAL: usize = 256 * 1024;
pub const MOST: usize = 1024 * 1024;

const WINDOW: usize = 64;

/// The first 256 numbers of SplitMix64 from 0. They only have to look random and to be the same everywhere.
const GEAR: [u64; 256] = {
    let mut table = [0; 256];
    let mut state = 0;
    let mut n = 0;
    while n < 256 {
        (state, table[n]) = split_mix(state);
        n += 1;
    }
    table
};

const fn split_mix(state: u64) -> (u64, u64) {
    let state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (state, z ^ (z >> 31))
}

/// The length of the first piece of `bytes`, which are the rest of the file or at least `MOST` of it.
pub fn cut(bytes: &[u8]) -> usize {
    cut_at(bytes, [LEAST, USUAL, MOST])
}

/// The same with other sizes, for measuring what they would mean.
#[doc(hidden)]
pub fn cut_at(bytes: &[u8], [least, usual, most]: [usize; 3]) -> usize {
    let end = bytes.len().min(most);
    if end <= least {
        return end;
    }
    let roll = |number: u64, byte: u8| (number << 1).wrapping_add(GEAR[byte as usize]);
    let mut number = bytes[least - WINDOW..least - 1]
        .iter()
        .fold(0, |number, &byte| roll(number, byte));
    let bits = usual.ilog2();
    // Below the usual size a cut is four times as rare as it would have to be for that size, and from there on four times
    // as frequent.
    for (from, to, zeros) in [(least, usual.min(end), bits + 2), (usual, end, bits - 2)] {
        // `from` is the first length that is tried, and its last byte is the first one that is new.
        for (more, &byte) in bytes[from.min(end) - 1..to - 1].iter().enumerate() {
            number = roll(number, byte);
            if number >> (64 - zeros) == 0 {
                return from + more;
            }
        }
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(mut state: u64, size: usize) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(size + 8);
        while bytes.len() < size {
            let number;
            (state, number) = split_mix(state);
            bytes.extend(number.to_le_bytes());
        }
        bytes.truncate(size);
        bytes
    }

    fn cuts(mut bytes: &[u8]) -> Vec<usize> {
        let mut lengths = Vec::new();
        while !bytes.is_empty() {
            let length = cut(bytes);
            lengths.push(length);
            bytes = &bytes[length..];
        }
        lengths
    }

    #[test]
    fn the_cuts_are_the_ones_in_the_contract() {
        assert_eq!(GEAR[0], 0xe220_a839_7b1d_cdaf);
        let lengths = [
            363938, 158742, 297275, 284339, 332495, 312084, 468440, 184126, 313275, 209699, 269657,
            456178, 297928, 246128,
        ];
        assert_eq!(cuts(&noise(1, 4 << 20)), lengths);
    }
    #[test]
    fn pieces_have_the_sizes_that_a_plan_counts_on() {
        for bytes in [
            noise(7, 40 << 20),
            vec![0; 5 << 20],
            vec![255; 100],
            noise(9, LEAST),
            noise(9, LEAST + 1),
        ] {
            let lengths = cuts(&bytes);
            let (last, others) = lengths.split_last().unwrap();
            assert!(others.iter().all(|length| (LEAST..=MOST).contains(length)));
            assert!((1..=MOST).contains(last));
            assert_eq!(lengths.iter().sum::<usize>(), bytes.len());
        }
        let mean = (40 << 20) / cuts(&noise(7, 40 << 20)).len();
        assert!((250_000..320_000).contains(&mean), "{mean}");
    }

    /// A run of one byte never looks like a cut, or a file full of zeros would be thousands of small pieces.
    #[test]
    fn long_runs_give_few_pieces() {
        for byte in 0..=255 {
            assert_eq!(cuts(&vec![byte; 3 * MOST]), [MOST; 3], "{byte}");
        }
    }

    #[test]
    fn an_insertion_moves_only_the_cuts_near_it() {
        let before = noise(11, 30 << 20);
        let mut after = before.clone();
        after.splice(10_000_000..10_000_000, [1, 2, 3]);
        let ends = |bytes: &[u8]| {
            let mut at = 0;
            cuts(bytes)
                .into_iter()
                .map(|length| {
                    at += length;
                    bytes.len() - at
                })
                .collect::<Vec<_>>()
        };
        let (old, new) = (ends(&before), ends(&after));
        let moved = new
            .iter()
            .filter(|end| !old.contains(end) && !old.contains(&(*end - 3)))
            .count();
        assert!(moved <= 3, "{moved} cuts are somewhere else");
    }
}
