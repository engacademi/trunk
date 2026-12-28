//! Files into boxes and out of them again, as docs/trunk/LARGE_FILES.md of the website describes it.
use std::{
    collections::HashSet,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use trunk_large::{
    boxes::{check_head, list, Made},
    fill::{fill, Filled, Known, Place},
    join::{read_at, Part},
    Card, Error, Id, Plan, Press, BOX,
};

const MIB: usize = 1 << 20;
const ON: &(dyn Fn(u64) -> bool + Sync) = &|_| true;

/// The same numbers in every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z ^ (z >> 31)
    }
    fn below(&mut self, limit: usize) -> usize {
        (self.roll() % limit as u64) as usize
    }
    fn noise(&mut self, size: usize) -> Vec<u8> {
        (0..size).map(|_| self.roll() as u8).collect()
    }
    /// Lines like those of a STEP file.
    fn text(&mut self, size: usize) -> Vec<u8> {
        let mut text = Vec::with_capacity(size + 80);
        while text.len() < size {
            let [x, y] = [self.below(100_000), self.below(9_000)];
            text.extend(format!("CARTESIAN_POINT('',({x}.{y},{y}.5,0.));\n").bytes());
        }
        text.truncate(size);
        text
    }
}

struct Store(tempfile::TempDir);

impl Store {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }
    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        fs::write(self.path(name), bytes).unwrap();
        self.path(name)
    }
    fn fill(&self, files: &[&Path], known: &Known) -> (Vec<Filled>, Vec<Made>) {
        fill(files, self.0.path(), known, ON).unwrap()
    }
    fn stored(&self, place: Place) -> Vec<u8> {
        let file = File::open(self.path(&place.in_box.to_string())).unwrap();
        let mut bytes = vec![0; place.stored as usize];
        read_at(&file, &mut bytes, place.offset.into()).unwrap();
        bytes
    }
    fn piece(&self, plan: &Plan, n: usize) -> Vec<u8> {
        let piece = plan.pieces[n];
        self.stored(Place {
            in_box: plan.boxes[piece.in_box as usize],
            offset: piece.offset,
            stored: piece.stored,
        })
    }
    /// Put the missing pieces of a file into it, in an order of its own and by several threads.
    fn finish(&self, part: &Part, dice: &mut Dice) -> bool {
        let mut missing = part.missing();
        for n in (1..missing.len()).rev() {
            missing.swap(n, dice.below(n + 1));
        }
        std::thread::scope(|scope| {
            let follow = scope.spawn(|| part.follow(&|_| true).unwrap());
            for some in missing.chunks(missing.len().div_ceil(3).max(1)) {
                scope.spawn(move || {
                    let mut press = Press::new().unwrap();
                    for &n in some {
                        part.put(n, &self.piece(part.plan(), n), &mut press)
                            .unwrap();
                    }
                });
            }
            follow.join().unwrap()
        })
    }
}

fn known(filled: &[Filled]) -> Known {
    let mut known = Known::new();
    for plan in filled.iter().map(|f| &f.plan) {
        for piece in &plan.pieces {
            let place = Place {
                in_box: plan.boxes[piece.in_box as usize],
                offset: piece.offset,
                stored: piece.stored,
            };
            known.insert(piece.id, place);
        }
    }
    known
}

#[test]
fn files_come_back_as_they_were() {
    let (store, mut dice) = (Store::new(), Dice(1));
    let contents = [
        dice.text(20 * MIB + 17),
        dice.noise(40 * MIB),
        vec![0; 9 * MIB],
        [dice.text(5 * MIB), vec![0; 7 * MIB], dice.noise(3 * MIB)].concat(),
        b"small".to_vec(),
        Vec::new(),
    ];
    let paths: Vec<PathBuf> = (0..)
        .zip(&contents)
        .map(|(n, c)| store.write(&format!("in{n}"), c))
        .collect();
    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    let (filled, made) = store.fill(&paths, &Known::new());

    // Every box is what its name says, and its list tells where the pieces are.
    let mut last = HashSet::new();
    for one in &made {
        let bytes = fs::read(store.path(&one.id.to_string())).unwrap();
        assert_eq!((Id::of(&bytes), bytes.len() as u64), (one.id, one.size));
        assert!(bytes.len() <= BOX);
        check_head(&bytes[..28]).unwrap();
        let entries = list(&mut File::open(store.path(&one.id.to_string())).unwrap()).unwrap();
        for entry in &entries {
            let stored = &bytes[entry.offset as usize..][..entry.stored as usize];
            let whole = Press::new()
                .unwrap()
                .unpack(stored, entry.length as usize)
                .unwrap();
            assert_eq!(Id::of(&whole), entry.id);
        }
        last = entries.iter().map(|e| (e.offset, e.stored)).collect();
    }
    assert!(
        made.len() >= 3,
        "{} boxes for 40 MB of noise and more",
        made.len()
    );

    for (n, (content, filled)) in contents.iter().zip(&filled).enumerate() {
        let card = Card {
            id: Id::of(content),
            size: content.len() as u64,
        };
        assert_eq!(filled.plan.card, card);
        assert!(
            last.contains(&(filled.at.offset, filled.at.stored)),
            "plans are in the last box"
        );
        let plan = Plan::unpack(&store.stored(filled.at)).unwrap();
        assert_eq!(plan, filled.plan);
        assert!(!plan.boxes.contains(&filled.at.in_box));
        let part = Part::open(&store.path(&format!("out{n}")), plan, ON).unwrap();
        assert!(store.finish(&part, &mut dice));
        assert!(
            fs::read(store.path(&format!("out{n}"))).unwrap() == *content,
            "file {n}"
        );
    }
    // Zeros are stored once, whatever their number.
    assert!(filled[2].fresh <= 2 * MIB as u64 && filled[2].plan.pieces.len() == 9);
    // The same files give the same boxes.
    let again = Store::new();
    assert_eq!(
        fill(&paths, again.0.path(), &Known::new(), ON).unwrap().1,
        made
    );
}

#[test]
fn a_small_change_stores_little() {
    let (store, mut dice) = (Store::new(), Dice(2));
    let before = dice.text(60 * MIB);
    let (first, _) = store.fill(&[&store.write("a", &before)], &Known::new());
    let mut after = before.clone();
    after.splice(30 * MIB..30 * MIB, *b"one line more\n");
    after.splice(5 * MIB..5 * MIB + 9, []);
    after.extend(b"and one at the end\n");
    let (second, made) = store.fill(&[&store.write("b", &after)], &known(&first));
    let (sent, old, new) = (
        made.iter().map(|m| m.size).sum::<u64>(),
        &first[0].plan,
        &second[0].plan,
    );
    assert!(
        second[0].fresh < 3 * MIB as u64,
        "{} bytes are new",
        second[0].fresh
    );
    assert!(sent < MIB as u64, "{sent} bytes are sent");
    assert_eq!(new.boxes.len(), old.boxes.len() + 1);

    // Whoever has the older file takes the rest from there.
    let part = Part::open(&store.path("c"), new.clone(), ON).unwrap();
    let older = File::open(store.path("a")).unwrap();
    let mut starts = std::collections::HashMap::new();
    old.pieces.iter().fold(0, |at, piece| {
        starts.insert(piece.id, at);
        at + u64::from(piece.length)
    });
    for n in part.missing() {
        if let Some(from) = starts.get(&new.pieces[n].id) {
            part.copy(n..n + 1, &older, *from, ON).unwrap();
        }
    }
    let missing: u64 = part
        .missing()
        .iter()
        .map(|&n| u64::from(new.pieces[n].length))
        .sum();
    assert_eq!(missing, second[0].fresh);
    assert!(store.finish(&part, &mut dice));
    assert!(fs::read(store.path("c")).unwrap() == after);

    // Nothing changed: nothing is stored but the plan.
    let (third, made) = store.fill(&[&store.path("b")], &known(&second));
    assert_eq!((third[0].fresh, made.len()), (0, 1));
}

#[test]
fn a_file_that_was_interrupted_goes_on() {
    let (store, mut dice) = (Store::new(), Dice(3));
    let content = [dice.text(12 * MIB), vec![0; 3 * MIB]].concat();
    let (filled, _) = store.fill(&[&store.write("a", &content)], &Known::new());
    let plan = &filled[0].plan;
    let count = plan.pieces.len();
    let part = Part::open(&store.path("b"), plan.clone(), ON).unwrap();
    let mut press = Press::new().unwrap();
    for n in (0..count).step_by(2) {
        part.put(n, &store.piece(plan, n), &mut press).unwrap();
    }
    let wrong = part.put(1, &store.piece(plan, 0), &mut press);
    assert!(matches!(wrong, Err(Error::Damaged)));
    // Somebody waits for the whole file, and is told that it will not come.
    std::thread::scope(|scope| {
        let follow = scope.spawn(|| part.follow(&|_| true));
        part.stop();
        assert!(matches!(follow.join().unwrap(), Err(Error::Stopped)));
    });
    drop(part);
    // The disk lost some of what was written.
    let mut bytes = fs::read(store.path("b")).unwrap();
    bytes[1000] ^= 1;
    fs::write(store.path("b"), &bytes).unwrap();
    let here = AtomicU64::new(0);
    let count_here = |n| {
        here.fetch_add(n, Ordering::Relaxed);
        true
    };
    let part = Part::open(&store.path("b"), plan.clone(), &count_here).unwrap();
    let missing = part.missing();
    assert!(missing.contains(&0) && missing.contains(&1) && !missing.contains(&2));
    let still: u64 = missing
        .iter()
        .map(|&n| u64::from(plan.pieces[n].length))
        .sum();
    assert_eq!(here.load(Ordering::Relaxed) + still, content.len() as u64);
    assert!(store.finish(&part, &mut dice));
    assert!(fs::read(store.path("b")).unwrap() == content);
}

/// Most of a large download may still be missing when it goes on. Looking for it costs no time where the system knows holes.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn what_never_arrived_is_not_read() {
    let (store, mut dice) = (Store::new(), Dice(8));
    let length = trunk_large::PIECE;
    let (some, zeros) = (dice.noise(length), vec![0; MIB]);
    let mut pieces = Vec::new();
    for n in 0..100_000 {
        let contents = [&some, &zeros][usize::from(n == 7)];
        let id = match n {
            5 | 7 => Id::of(contents),
            n => Id::of(format!("{n}").as_bytes()),
        };
        pieces.push(trunk_large::Piece {
            in_box: 0,
            offset: 28,
            stored: length as u32,
            length: contents.len() as u32,
            id,
        });
    }
    let size = pieces.iter().map(|piece| u64::from(piece.length)).sum();
    let card = Card {
        id: Id::of(b"never complete"),
        size,
    };
    let boxes = vec![Id::of(b"a box")];
    let plan = Plan {
        card,
        boxes,
        pieces,
    };
    let part = Part::open(&store.path("b"), plan.clone(), ON).unwrap();
    part.put(5, &some, &mut Press::new().unwrap()).unwrap();
    drop(part);
    let start = std::time::Instant::now();
    let missing = Part::open(&store.path("b"), plan, ON).unwrap().missing();
    let time = start.elapsed().as_secs();
    assert!(!missing.contains(&5) && !missing.contains(&7) && missing.len() == 99_998);
    assert!(time < 10, "{time} seconds for 400 GB that are not there");
}

#[test]
fn an_older_file_that_was_changed_in_secret_is_found_out() {
    let (store, mut dice) = (Store::new(), Dice(4));
    let content = dice.text(10 * MIB);
    let (filled, _) = store.fill(&[&store.write("a", &content)], &Known::new());
    let plan = &filled[0].plan;
    let mut other = content.clone();
    other[4 * MIB] ^= 1;
    let older = File::open(store.write("older", &other)).unwrap();
    let part = Part::open(&store.path("b"), plan.clone(), ON).unwrap();
    part.copy(0..plan.pieces.len(), &older, 0, ON).unwrap();
    assert!(part.missing().is_empty() && !part.follow(&|_| true).unwrap());
    part.doubt(ON).unwrap();
    assert_eq!(part.missing().len(), 1);
    assert!(store.finish(&part, &mut dice));
    assert!(fs::read(store.path("b")).unwrap() == content);
}

#[test]
fn work_stops_when_it_is_told_to() {
    let (store, mut dice) = (Store::new(), Dice(5));
    let path = store.write("a", &dice.noise(30 * MIB));
    for limit in [1, 10 * MIB as u64, 29 * MIB as u64] {
        let done = AtomicU64::new(0);
        let some = |n| done.fetch_add(n, Ordering::Relaxed) + n < limit;
        let stopped = fill(&[&path, &path], store.0.path(), &Known::new(), &some);
        assert!(matches!(stopped, Err((None, Error::Stopped))));
    }
    let missing = fill(
        &[&path, &store.path("nowhere")],
        store.0.path(),
        &Known::new(),
        ON,
    );
    assert!(matches!(missing, Err((Some(1), Error::Io(_)))));
}

#[test]
fn hostile_boxes_and_plans_do_no_harm() {
    let (store, mut dice) = (Store::new(), Dice(6));
    let content = [dice.text(2 * MIB), dice.noise(MIB)].concat();
    let (filled, made) = store.fill(&[&store.write("a", &content)], &Known::new());
    let whole = fs::read(store.path(&made[0].id.to_string())).unwrap();
    let plan = filled[0].plan.bytes();
    let mut press = Press::new().unwrap();
    let mut read = |bytes: &[u8]| {
        let path = store.write("box", bytes);
        for entry in list(&mut File::open(path).unwrap()).unwrap_or_default() {
            let stored = &bytes[entry.offset as usize..][..entry.stored as usize];
            if let Ok(piece) = press.unpack(stored, entry.length as usize) {
                assert_eq!(piece.len(), entry.length as usize);
            }
        }
    };
    let end = whole.len() - 600;
    for _ in 0..3000 {
        let mut bytes = whole.clone();
        // Where the list is, and where the first piece begins.
        let at = [dice.below(40), end + dice.below(600)][dice.below(2)];
        bytes[at] = dice.roll() as u8;
        read(&bytes);
        let mut bytes = plan.clone();
        let at = dice.below(bytes.len());
        bytes[at] = [dice.roll() as u8, 0, 255][dice.below(3)];
        if let Ok(plan) = Plan::read(&bytes) {
            assert_eq!(
                plan.pieces.iter().map(|p| u64::from(p.length)).sum::<u64>(),
                plan.card.size
            );
            assert!(plan
                .pieces
                .iter()
                .all(|p| (p.in_box as usize) < plan.boxes.len()));
        }
    }
    for size in [0, 1, 27, 39, 40, 41, 100, whole.len() - 1] {
        read(&whole[..size]);
    }
    let mut encrypted = whole.clone();
    encrypted[9] = 1;
    let mut open = File::open(store.write("box", &encrypted)).unwrap();
    assert!(matches!(list(&mut open), Err(Error::Encrypted)));
    // A piece that claims to be short and is not.
    let bomb = zstd::bulk::compress(&vec![7; 4 * MIB], 1).unwrap();
    assert!(matches!(press.unpack(&bomb, 100_000), Err(Error::Damaged)));
    assert!(matches!(
        press.unpack(&bomb, 4 * MIB + 1),
        Err(Error::Damaged)
    ));
    assert_eq!(press.unpack(&bomb, 4 * MIB).unwrap().len(), 4 * MIB);
}
