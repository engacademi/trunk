//! Large files for measurements, and how fast one goes into boxes and comes out again.
//!
//! `speed make FILE MEGABYTES [SEED [HOLES]]` writes a file as engineers have them: two thirds are lines of numbers, as in STEP
//! and results, and one third is binary numbers, as in meshes. HOLES percent of it are zeros that take no room on the
//! disk. `speed run FILE FOLDER` puts it into boxes there and together again. With the feature `times` and TRUNK_TIMES it says
//! where the time went.
use std::{
    fs::{self, File},
    io::{BufWriter, Seek, SeekFrom, Write},
    path::Path,
    time::Instant,
};
use trunk_large::{
    fill::{fill, Known, Place},
    join::{read_at, Part},
    times, Press,
};

fn random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let z = (*state ^ (*state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z ^ (z >> 31)
}

/// Zeros come in stretches of this many bytes.
const STRETCH: usize = 16 << 20;

fn make(path: &Path, size: usize, mut seed: u64, holes: usize) -> std::io::Result<()> {
    let file = File::create(path)?;
    file.set_len(size as u64)?;
    let mut out = BufWriter::with_capacity(1 << 20, file);
    let (mut written, mut line) = (0, 0u64);
    let mut block = Vec::with_capacity(1 << 20);
    while written < size {
        if written % STRETCH == 0 && written / STRETCH * 37 % 100 < holes {
            written += STRETCH;
            out.seek(SeekFrom::Start(written as u64))?;
            continue;
        }
        block.clear();
        if written >> 23 & 1 == 0 || written >> 22 & 1 == 0 {
            while block.len() < 1 << 19 {
                line += 1;
                let number = random(&mut seed);
                writeln!(
                    block,
                    "#{line}=CARTESIAN_POINT('',({}.{},{}.5,0.));",
                    number % 4096,
                    number >> 40 & 0xffff,
                    number >> 12 & 1023
                )?;
            }
        } else {
            let mut x = 0f32;
            while block.len() < 1 << 19 {
                let number = random(&mut seed);
                x += (number & 255) as f32 / 256.;
                block.extend(x.to_le_bytes());
                block.extend(((number >> 8 & 0xffff) as f32 * 0.25).to_le_bytes());
            }
        }
        let some = block
            .len()
            .min(size - written)
            .min(STRETCH - written % STRETCH);
        out.write_all(&block[..some])?;
        written += some;
    }
    out.flush()
}

fn say_times() {
    for line in times::lines() {
        println!("  {line}");
    }
}

fn peak() -> String {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .unwrap_or("?")
        .trim()
        .to_owned()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["make", file, size, ref more @ ..] => {
            let size = size.parse::<usize>().unwrap() * 1_000_000;
            let number = |n: usize, usual| more.get(n).map_or(usual, |word| word.parse().unwrap());
            make(Path::new(file), size, number(0, 1), number(1, 0) as usize).unwrap();
        }
        ["run", file, folder] => {
            let (file, folder) = (Path::new(file), Path::new(folder));
            let size = file.metadata().unwrap().len() as f64 / 1e6;
            let start = Instant::now();
            let (filled, made) = fill(&[file], folder, &Known::new(), &|_| true).unwrap();
            let time = start.elapsed().as_secs_f64();
            let stored = made.iter().map(|m| m.size).sum::<u64>() as f64 / 1e6;
            println!(
                "into {} boxes: {time:.1} s, {:.0} MB/s, {stored:.0} of {size:.0} MB, peak {}",
                made.len(),
                size / time,
                peak()
            );
            let plan = &filled[0].plan;
            println!(
                "{} pieces, a plan of {} bytes",
                plan.pieces.len(),
                filled[0].at.stored
            );
            say_times();
            let mut known = Known::new();
            for piece in &plan.pieces {
                known.insert(
                    piece.id,
                    Place {
                        in_box: plan.boxes[piece.in_box as usize],
                        offset: piece.offset,
                        stored: piece.stored,
                    },
                );
            }
            let start = Instant::now();
            fill(&[file], folder, &known, &|_| true).unwrap();
            let time = start.elapsed().as_secs_f64();
            println!(
                "again, unchanged: {time:.1} s, {:.0} MB/s, peak {}",
                size / time,
                peak()
            );
            say_times();
            let start = Instant::now();
            let part = Part::open(&folder.join("out"), plan.clone(), &|_| true).unwrap();
            let boxes: Vec<File> = plan
                .boxes
                .iter()
                .map(|id| File::open(folder.join(id.to_string())).unwrap())
                .collect();
            let next = std::sync::atomic::AtomicUsize::new(0);
            std::thread::scope(|scope| {
                let follow = scope.spawn(|| assert!(part.follow(&|_| true).unwrap()));
                for _ in 0..std::thread::available_parallelism().unwrap().get() {
                    scope.spawn(|| {
                        let mut press = Press::new().unwrap();
                        while let Some(piece) = plan
                            .pieces
                            .get(next.load(std::sync::atomic::Ordering::Relaxed))
                        {
                            let _ = piece;
                            let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(piece) = plan.pieces.get(n) else {
                                break;
                            };
                            let mut bytes = vec![0; piece.stored as usize];
                            read_at(
                                &boxes[piece.in_box as usize],
                                &mut bytes,
                                piece.offset.into(),
                            )
                            .unwrap();
                            part.put(n, &bytes, &mut press).unwrap();
                        }
                    });
                }
                follow.join().unwrap();
            });
            let time = start.elapsed().as_secs_f64();
            println!(
                "together again: {time:.1} s, {:.0} MB/s, peak {}",
                size / time,
                peak()
            );
            say_times();
        }
        _ => eprintln!("speed make FILE MEGABYTES [SEED [HOLES]], speed run FILE FOLDER"),
    }
}
