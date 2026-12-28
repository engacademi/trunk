//! Compile through validation/mechanical_probe.py against either revision's scene parser.
mod scene;
#[cfg(candidate)]
mod electrical;
mod schematic {
    pub fn parse(_: &[u8]) -> Result<super::scene::Scene, String> {
        Err("not a CAD fixture".into())
    }
}
use std::{env, fs, time::Instant};
fn main() {
    let inputs: Vec<_> = env::args().skip(1).map(|s| fs::read(s).unwrap()).collect();
    let start = Instant::now();
    let pair = scene::Pair::new([0, 1].map(|i| scene::parse("part.obj", &inputs[i]).unwrap()));
    println!("{} us", start.elapsed().as_micros());
    for d in pair.deltas {
        println!("{} | {}", d.label, d.detail());
    }
}
