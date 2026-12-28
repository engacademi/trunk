# Large files

`trunk-large` is the format of files that are too large for Git: a card of 130 bytes that Git keeps, and the contents as compressed pieces in boxes of up to 32 MiB. `docs/trunk/LARGE_FILES.md` in the website's repository describes every byte and says why the sizes are what they are. This crate knows neither Git nor the network, and holds no file in memory.

```rust
let (filled, made) = fill(&[path], folder, &known, &report)?;       // boxes in `folder`, and a plan and a card for each file
let part = Part::open(beside, plan, &report)?;                      // what is there already counts
part.put(n, &stored, &mut press)?;                                  // from any thread, in any order
if part.follow(&report)? { /* the file is what its card says */ }   // hashes while pieces arrive
```

| Module | Contents |
| --- | --- |
| `card` | The pointer of Git LFS that stands for a file |
| `cut` | Where a file is cut. Every writer has to do it in the same way |
| `boxes`, `plan` | Boxes with their lists, and how a file is put together. Both may come from another person: every number is checked before it is used |
| `fill` | Files into boxes on every core, without the pieces that are known |
| `join` | A file from pieces that arrive in any order, checked as a whole |

`cargo run --release -p trunk-large --example cuts OLD NEW` shows what other sizes of pieces would mean for two versions of a file. `--example speed` makes files for measurements and times both directions. With `--features times` and `TRUNK_TIMES=1` it also tells what each step took, and how much of that a processor worked. A `development-api` build of Trunk does the same after every command.
