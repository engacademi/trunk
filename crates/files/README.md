# Files

`trunk-files` turns the one light file a design has in the cloud into the files other programs open, and edits made in those programs back into it. It takes a name and bytes and gives names and bytes. The only files it touches are those of the 3D engine.

```rust
let files = Files::new();
let written = files.write("amp.eapcb.json", &master, &choices)?;       // amp.kicad_pcb, amp.kicad_pro
let next = files.read_back("amp.eapcb.json", &master, &choices, &edited)?;
```

| Module | Contents |
| --- | --- |
| `kinds` | The kinds and types of `file_types.json`, which is the website's `backend/app/trunk/file_types.json`, and each person's choices. |
| `names` | Which files are designs, and safe names for the files inside them. |
| `json` | Changes one value in a JSON text and leaves every other byte alone. |
| `board`, `sexpr` | KiCad boards, their settings, rules and companions, and whether two KiCad files say the same. |
| `cad`, `dxf`, `model` | Drawings and SolidCraft models. |
| `engine`, `zip` | SolidCraft's own program, which makes STEP and other files from a model: fetching, checking and running it. |
| `code` | HDL, firmware and imported source projects. |
| `results` | Recordings, figures, material selections and mechanical studies as tables, and recordings as VCD. |
| `circuit`, `sandbox` | Circuits as KiCad schematics and SPICE files, and back. |
| `compare` | What changed between two versions of a design, a line for each difference, as the website's comparison says it. |

## Circuits

The website's own converters make the circuit files, so a file made here is the file the website makes, byte for byte. They come as one script, `src/circuit.js`, which runs in a sandbox without files, network, clock or chance, and with limits on time and memory. Build the script from the website whenever its `lib/trunk-files` or `lib/compare` changes:

```sh
node scripts/build-trunk-files.mjs PATH/crates/files/src/circuit.js     # in the website's _front/engacademy-fe
```

When a file comes out differently, raise `VERSION` in `src/lib.rs` and write the two checksums in `tests/fixtures/rectifier.sha256` anew. The website's `tests/trunk-files.test.mjs` holds the same two.

The website's `tests/trunk_files/` compares the files with the website's solver, using KiCad and ngspice: every device, all samples, random circuits, and random edits in both programs.

## The 3D engine

A model that is an imported STEP file is that file again, without any engine. Every other model needs SolidCraft 0.42.0, the version the website uses. It is a program of its own, about 190 MB, and it is not part of Trunk:

```rust
if files.needs_engine(name, &master, &choices) {
    for place in files.engine_downloads() {                              // url, size and SHA-256, the best place first
        let Ok(archive) = fetch(&place) else { continue };
        files.install_engine(&mut File::open(archive)?)?;                // checks it and keeps it in the person's cache folder
        break;
    }
}
```

The best place is a release of Trunk with archives of about 52 MB that `packaging/engine.py` made: the program and its licences, every file the official one, without the CAD application that is in the official archives of 172 MB. Those come next, and are the only ones for ARM and macOS.

Until it is there, such a model is written as its SolidCraft design, with a note. Write the design again once it is. The engine runs in an empty folder of its own, without this computer's settings, for at most 60 seconds, and is given only designs that this library read and wrote itself.

A STEP file has a shape and no steps. When an edited one comes back with the shape it had, the model keeps its steps. Otherwise it takes the place of the model, and `loses` says so first.

Tests run with a stand-in for the engine. To run them with the real one as well:

```sh
TRUNK_ENGINE=solidcraft-cli-0.42.0-linux-x86_64.tar.zst cargo test -p trunk-files --test models -- --include-ignored
```

## Trying it on real designs

```sh
cargo run -p trunk-files --example files -- write amp.easim.json out circuit=cir
cargo run -p trunk-files --example files -- back amp.easim.json out circuit=cir > next.easim.json
cargo run -p trunk-files --example files -- engine solidcraft-cli-0.42.0-linux-x86_64.tar.zst     # keeps the 3D engine
```

What each type keeps and loses is listed in the website's `docs/trunk/FILE_TYPES.md`. Run `cargo test --locked -p trunk-files`.
