//! What cutting with other sizes means for real files: `cuts OLD NEW [OLD NEW …]`.
use ring::digest::{digest, SHA256};
use std::{collections::HashSet, fs, time::Instant};
use trunk_large::cut::cut_at;

fn pieces(sizes: [usize; 3], bytes: &[u8]) -> Vec<(&[u8], Vec<u8>)> {
    let mut rest = bytes;
    let mut found = Vec::new();
    while !rest.is_empty() {
        let (piece, after) = rest.split_at(cut_at(rest, sizes));
        found.push((piece, digest(&SHA256, piece).as_ref().to_vec()));
        rest = after;
    }
    found
}

fn main() {
    let names: Vec<String> = std::env::args().skip(1).collect();
    println!("usual KiB, pieces, mean KiB, new pieces, their MB, sent MB, whole MB, cut MB/s");
    for pair in names.chunks(2) {
        let [old, new] = pair else {
            panic!("cuts OLD NEW [OLD NEW …]");
        };
        println!("{new}");
        let (old, new) = (fs::read(old).unwrap(), fs::read(new).unwrap());
        for usual in [64, 128, 256, 512, 1024, 2048].map(|n| n * 1024) {
            let sizes = [usual / 4, usual, (usual * 4).min(4 << 20)];
            let start = Instant::now();
            let mut rest = &new[..];
            while !rest.is_empty() {
                rest = &rest[cut_at(rest, sizes)..];
            }
            let time = start.elapsed().as_secs_f64();
            let mut known: HashSet<_> = pieces(sizes, &old).into_iter().map(|p| p.1).collect();
            let after = pieces(sizes, &new);
            let (mut count, mut fresh, mut sent, mut whole) = (0, 0, 0, 0);
            for (piece, id) in &after {
                let stored = zstd::bulk::compress(piece, 1).unwrap().len();
                let stored = stored.min(piece.len());
                whole += stored;
                if known.insert(id.clone()) {
                    count += 1;
                    fresh += piece.len();
                    sent += stored;
                }
            }
            let mb = |bytes: usize| bytes as f64 / 1e6;
            println!(
                "{:5} {:6} {:6} {count:5} {:9.3} {:9.3} {:9.2} {:6.0}",
                usual / 1024,
                after.len(),
                new.len() / 1024 / after.len(),
                mb(fresh),
                mb(sent),
                mb(whole),
                mb(new.len()) / time,
            );
        }
    }
}
