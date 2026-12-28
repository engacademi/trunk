"""Compare both versions' actual Rust parser and Pair on the same EASIM bytes, without a GUI."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
SOURCE = Path("crates/viewer/src")
BASE_SOURCE = Path("src/bin/desktop")
BASE = "a7fc414"
EXPECTED = {
    "Position  (1010, 310) → (960, 320)", "Mirrored  false → true",
    "Reference  C1 → C2", "Rotation  90° → 180°", "Series resistance  0 Ω → 12 Ω",
    "Capacitance  1 µF → 2.2 µF", "Source pin  series-current.n → resistor.n",
    "Destination pin  capacitor.p → capacitor.n",
}
DRIVER = '''
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (a,b) = (std::fs::read(&args[0]).unwrap(), std::fs::read(&args[1]).unwrap());
    let compare = || scene::Pair::new([schematic::parse(std::hint::black_box(&a)).unwrap(), schematic::parse(std::hint::black_box(&b)).unwrap()]);
    let p = compare();
    let start = std::time::Instant::now();
    for _ in 0..350 { let result=std::hint::black_box(compare()); assert_eq!(result.deltas.len(), p.deltas.len()); }
    println!("{}", serde_json::json!({"us":start.elapsed().as_micros()/350, "rows":p.deltas.iter().map(|d| &d.detail).collect::<Vec<_>>()}));
}
'''


def run():
    cargo = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo.exe")
    packages = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf8"))["package"]
    version = next(p["version"] for p in packages if p["name"] == "serde_json")
    with tempfile.TemporaryDirectory() as folder:
        temp = Path(folder)
        manifest = '[package]\nname="electrical-measure"\nversion="0.0.0"\nedition="2021"\n[dependencies]\nserde_json="=' + version + '"\n'
        for name in ["baseline", "candidate"]:
            directory = temp / name
            directory.mkdir()
            modules = ["schematic", "scene"]
            for filename in ["schematic.rs", "scene.rs"] + ([] if name == "baseline" else ["electrical.rs", "circuit-fields.tsv", "metrology.rs"]):
                data = (subprocess.check_output(["git", "show", BASE + ":" + (BASE_SOURCE / filename).as_posix()], cwd=ROOT)
                        if name == "baseline" else (ROOT / SOURCE / filename).read_bytes())
                (directory / filename).write_bytes(data)
            if name == "candidate":
                modules.append("electrical")
            (directory / "main.rs").write_text("#![allow(dead_code)]\n" + "".join("mod " + m + ";\n" for m in modules) + DRIVER, encoding="utf8")
            manifest += '\n[[bin]]\nname="' + name + '"\npath="' + name + '/main.rs"\n'
        (temp / "Cargo.toml").write_text(manifest, encoding="utf8")
        a = ROOT / "examples/compare/main/filter.easim.json"
        document = json.loads(a.read_text(encoding="utf8"))
        cap = document["design"]["nodes"][4]
        cap["params"]["values"].update(value="2.2u", esr="12")
        cap["params"].update(reference="C2", rotation=180, mirrored=True)
        cap["position"] = {"x":960,"y":320}
        document["design"]["edges"][3].update(input="n", **{"from":"resistor"})
        b=temp/"revision.easim.json"
        b.write_text(json.dumps(document),encoding="utf8")
        subprocess.run([cargo,"build","--release","--offline","--target-dir",str(temp/"target")],cwd=temp,check=True)
        for trial in range(5):
            for name in (["baseline","candidate"] if trial % 2 == 0 else ["candidate","baseline"]):
                exe=temp/"target"/"release"/(name+(".exe" if os.name=="nt" else ""))
                result=json.loads(subprocess.check_output([exe,a,b],encoding="utf8"))
                exact=len(EXPECTED.intersection(result["rows"]))
                assert (len(result["rows"]),exact)==((2,0) if name=="baseline" else (8,8)),result
                print(f"{trial+1} {name} {exact}/8 independently focusable details, {result['us']} us/success",flush=True)


if __name__ == "__main__":
    run()
