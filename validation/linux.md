# Linux client verification

## Trunk 0.3

Ubuntu 22.04.2 LTS under WSL2 built the native release desktop and terminal binaries with Rust 1.95.0 and Git 2.34.1. The shipping build used `cargo build --locked --release --features desktop --bins`.

- The release fixture run passed 19 library, account, project-discovery and working-copy tests, including cross-process credential storage in an isolated Linux Secret Service. The production feature set passed five library and account tests, including rejection of a loopback account server.
- The release desktop test run passed nine checks covering project-list state, initials, binary and text previews, object-level comparison, model and circuit gestures, and depth-tested geometry drawing. These ran through native Rust fixtures. Windows provides the framebuffer captures for the packaged desktop experience.
- The local target cache lived in the WSL distribution. Both operating systems used the same source checkout and Cargo.lock. Local test fixtures represented the Eng Academi account and website services.

## Trunk 0.2 account and versioning workflows

Ubuntu 22.04.2 LTS on x86-64 WSL2 ran the native release CLI with Rust/Cargo 1.95.0, Git 2.34.1, OpenSSL 3.0.2 and D-Bus 1.12.20. Cargo read the standalone source checkout from the Windows mount. Compiler output and disposable test repositories lived under the distribution’s `/tmp`.

| Configuration | Result |
| --- | --- |
| `cargo test --release --locked --features development-api --lib --test account --test local_workflows -- --include-ignored` | 17 passed. The loopback service required an active bearer. Separate CLI processes signed in with a password, read the saved session, signed in with a bearer and signed out. The production credential store was untouched. Commands covered staging, merging, simulation execution and byte-preserving branch checkout. |
| `cargo test --release --locked --lib --test account` | 5 passed. A shipping build refused a loopback API before initializing the project. Help and version worked without account access. |

For the credential storage check, install `pkg-config libssl-dev libdbus-1-dev gnome-keyring`. Start a private `dbus-run-session` with disposable `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME` and `XDG_RUNTIME_DIR` directories. Unlock a test keyring with `gnome-keyring-daemon --unlock --components=secrets` in that session before running the first command. The first wrapper invocation lacked Cargo on PATH. A retry ran the storage test successfully and then hit a trailing Windows carriage return in the wrapper. The final invocation ran the complete suite and exited successfully. No hosted accounts or live projects were used.

## Historical 0.1 CLI qualification

A native x86-64 Linux release build and the CLI tests passed on Ubuntu 22.04.2 LTS under WSL2, kernel 6.18.58.1, with glibc 2.35, Rust/Cargo 1.99.1 and Git 2.34.1. The source copy, dependency cache, target directory and fixture repositories were on the distribution's ext4 filesystem under `/tmp`. The host website baseline was `b86174e928be160562605947bf471421bb610b26`. The Trunk crate included the proposed changes on top of that baseline.

| Check | First outcome |
| --- | --- |
| `cargo test --locked --no-default-features --all-targets` | 2 library and 9 CLI workflow tests passed. |
| `cargo test --release --locked --no-default-features --all-targets` | The same 11 tests passed. The CLI is an ELF 64-bit Linux executable. |
| Remote round trip | Two fresh projects linked to a loopback smart-HTTP fixture that required a test bearer. The author pushed a binary baseline, the reviewer pulled it, and the author pushed a separate topic branch. The reviewer fetched without changing the worktree, compared the topic, merged its reviewed revision into main and pushed. An independent bare-repository read recovered the exact expected bytes. All 12 HTTP requests succeeded. The fixture exercised the real Git HTTP backend and the Rust client. Website membership policies are exercised by the backend suite. |
| Analog | Native ngspice 36 ran both capacitances in the [RC example](../examples/rc-filter/README.md). A separate reader decoded the binary sweep from each Git revision. Each had 81 points. At 1584.893192 Hz the stored magnitudes of 0.708586968 V and 0.415241697 V matched the analytic transfer function within 1e-9 V. Switching to main restored its original RAW file byte for byte. ngspice reported the expected zero DC default for its AC-only source. |
| Digital | Trunk launched native Icarus Verilog 11.0 with `iverilog -o counter.vvp counter.v`, then launched `vvp counter.vvp`. The [counter fixture](../examples/digital-counter/README.md) reported count 4 as expected. |

## Reproduce the Linux build

From a fresh copy of the Trunk crate on a Linux filesystem, with Rust 1.99.1 and Git on PATH, run the two Cargo commands above. The pinned lockfile SHA-256 was `d6a412d9b1f82cead60e06b220318162eb4ba5a939825132fc6b3488f6855834`. To identify the exact CLI source snapshot that produced these results, run the following in the crate directory. For the copied input bytes this returned `80bb7e0f3b6bc51a1cc47852fdc6f99e56a1775800ddfde30feeed51a23550fe`.

```sh
sha256sum Cargo.toml Cargo.lock src/lib.rs src/local.rs src/main.rs src/remote.rs tests/local_workflows.rs | sha256sum
```

Linux desktop compilation and display were skipped on this WSL installation. It lacks `pkg-config` and the OpenSSL, Wayland and xkbcommon development headers. This trial used the existing OS installation. Dedicated macOS and Linux desktop CI are tracked in the Trunk workflow.
