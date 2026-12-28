//! Tries the library on real designs, next to the programs its files are for.
//!
//!     cargo run -p trunk-files --example files -- write amp.easim.json out [circuit=cir]
//!     cargo run -p trunk-files --example files -- back amp.easim.json out [circuit=cir] > next.easim.json
//!     cargo run --release -p trunk-files --example files -- merge base.easim.json mine.easim.json theirs.easim.json > both.easim.json
//!     cargo run -p trunk-files --example files -- engine ARCHIVE
//!     cargo run --release -p trunk-files --example files -- time THREADS designs/*.json
use std::{
    env,
    error::Error,
    fs,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};
use trunk_files::{Choices, Files};

fn choices(words: &[String]) -> Result<Choices, Box<dyn Error>> {
    let mut choices = Choices::default();
    for word in words {
        let (kind, id) = word.split_once('=').ok_or("Write kind=type.")?;
        choices.set(kind.parse()?, id)?;
    }
    Ok(choices)
}

fn main() -> Result<(), Box<dyn Error>> {
    let words: Vec<String> = env::args().skip(1).collect();
    let files = Files::new();
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["merge", base, mine, theirs] => {
            let begin = Instant::now();
            let joined =
                files.merge(mine, &fs::read(base)?, &fs::read(mine)?, &fs::read(theirs)?)?;
            eprintln!(
                "{:.1} s, {}",
                begin.elapsed().as_secs_f32(),
                if joined.is_some() {
                    "joined"
                } else {
                    "somebody has to choose"
                }
            );
            if let Some(next) = joined {
                std::io::Write::write_all(&mut std::io::stdout(), &next)?;
            }
        }
        ["write", master, folder, ..] => {
            let name = Path::new(master).file_name().ok_or("Name a design.")?;
            let written = files.write(
                &name.to_string_lossy(),
                &fs::read(master)?,
                &choices(&words[3..])?,
            )?;
            for file in &written.files {
                let to = Path::new(folder).join(&file.name);
                fs::create_dir_all(to.parent().ok_or("Name a folder.")?)?;
                fs::write(&to, &file.bytes)?;
                println!("{} {} bytes {:?}", file.name, file.bytes.len(), file.back);
            }
            written
                .notes
                .iter()
                .for_each(|note| println!("note: {note}"));
        }
        ["engine", archive] => files.install_engine(&mut fs::File::open(archive)?)?,
        ["back", master, folder, ..] => {
            let name = Path::new(master)
                .file_name()
                .ok_or("Name a design.")?
                .to_string_lossy()
                .to_string();
            let (design, choices) = (fs::read(master)?, choices(&words[3..])?);
            let written = files.write(&name, &design, &choices)?;
            let edited: Vec<_> = written
                .files
                .iter()
                .map(|file| {
                    (
                        file.name.clone(),
                        fs::read(Path::new(folder).join(&file.name)).ok(),
                    )
                })
                .collect();
            let back = files.read_back(&name, &design, &choices, &edited)?;
            back.notes.iter().for_each(|note| eprintln!("note: {note}"));
            back.loses
                .iter()
                .for_each(|what| eprintln!("loses: {what}"));
            eprintln!(
                "{}",
                if back.master == design {
                    "unchanged"
                } else {
                    "changed"
                }
            );
            std::io::Write::write_all(&mut std::io::stdout(), &back.master)?;
        }
        ["time", threads, ..] => {
            let (next, start, total) = (AtomicUsize::new(0), Instant::now(), &words[2..]);
            std::thread::scope(|scope| {
                for _ in 0..threads.parse().unwrap_or(1) {
                    scope.spawn(|| {
                        while let Some(path) = total.get(next.fetch_add(1, Ordering::Relaxed)) {
                            let name = path.rsplit('/').next().unwrap_or(path);
                            if let Ok(master) = fs::read(path) {
                                let _ = files.write(name, &master, &Choices::default());
                            }
                        }
                    });
                }
            });
            println!(
                "{} designs in {:.2} s",
                total.len(),
                start.elapsed().as_secs_f64()
            );
        }
        _ => return Err("Use write, back or time.".into()),
    }
    Ok(())
}
