# Making a release

One command on one Linux computer tests Trunk and makes every package. It does not need GitHub Actions, a Windows computer or an account.

```sh
packaging/release.sh
```

## Step by step

1. **Name the version** in `Cargo.toml`, under `[workspace.package]`. It is the only place. Run `cargo metadata > /dev/null` so that `Cargo.lock` follows, and commit both.
2. **Run `packaging/release.sh`.** It works on the last commit, says for each step how long it took, and stops at the first one that fails. Everything ends in `dist/`.
3. **Look** at `dist/pictures`: the app from each package on each system.
4. **Compare with a second computer.** Run the same command there on the same commit, copy its `SHA256SUMS`, and check the files against it: `cd dist && sha256sum -c OTHER/SHA256SUMS`. When they agree, the packages have what the source says and nothing of the computer that built them.
5. **Publish the files on GitHub** as a release of this repository. The files that were tested are the ones that go up:

   ```sh
   git tag v1.0.0 && git push origin v1.0.0
   gh release create v1.0.0 --title "Trunk 1.0.0" --notes-file docs/notes/1.0.0.md dist/trunk* dist/SHA256SUMS dist/solidcraft-cli*
   ```

   `dist/solidcraft-cli*` is only needed when [the 3D engine](#the-3d-engine) is new, as it was in 1.0.0. `packaging/steps.sh engine` puts it there, once `release.sh` is done.
6. **Download them again** and compare: `python3 packaging/packages.py published dist/latest.json` asks for every address in the list and stops when a size or a checksum is another one.
7. **Tell the website.** Copy `dist/latest.json` to `_front/engacademy-fe/public/trunk/latest.json` in the website's repository and deploy it. From then on the page [/trunk](https://www.engacademi.org/trunk) offers these files and Trunk tells people that there is a newer version. This comes last, because until then nobody looks for the files.
8. **Try it once on a real Windows computer**, from the website to a pushed commit. [What Wine cannot show](#what-is-tested-and-what-not) is worth ten minutes.

Never replace a file of a version that is published. The website, `latest.json` and people's own notes have its checksum. Make 1.0.1 instead.

## What the command does

| Step | |
| --- | --- |
| `style`, `lint` | `cargo fmt --check` and `cargo clippy` without a warning |
| `tests` | All tests, and that a program without `development-api` talks to Eng Academi only |
| `long_tests` | The app in a window of its own, a file of 5 GB, and the real 3D engine from its release. Needs the internet |
| `mac` | Everything still compiles for a Mac with an Apple chip, as far as that can be seen without a Mac |
| `script` | The website's converters are the ones inside Trunk, when the website's repository is beside this one |
| `wine_tests` | The tests of the Windows build, in Wine beside Git for Windows |
| `windows`, `linux` | The programs, the licences of everything in them, and the packages |
| `try_windows` | Installer and ZIP in Wine: over Trunk 0.5, a long PATH, silent, in another folder, an update while the app is open, a first day of work, signing in, pushing and pulling, removal |
| `try_linux` | `.deb`, tarball and AppImage in a clean Debian 12, Ubuntu 22.04 and Ubuntu 20.04: with and without a screen, a first day of work, signing in, pushing and pulling, removal |
| `announce` | `SHA256SUMS` and `latest.json` |

`packaging/release.sh --packages` leaves out the tests of the source when this commit passed them before. `--without TEST` leaves out one test that a computer cannot run. `packaging/steps.sh STEP` runs a single step in the present folder while you work on it.

### With Docker or without

Where there is Docker, everything happens on the computer that [`packaging/Dockerfile`](../packaging/Dockerfile) describes: one version of Ubuntu, its packages as they were on one day, and one version of Rust. So the same commit gives the same files wherever it runs. Without Docker, `sudo packaging/computer.sh` installs what is needed on Debian or Ubuntu, and Rust comes from [rustup.rs](https://rustup.rs). `packaging/release.sh --here` uses that way in any case. The Linux packages are then still the same everywhere, because their compiler is always the same. The Windows packages are only the same where mingw-w64 and NSIS have the same version as in the Dockerfile.

Plan for 30 GB of disk, 8 GB of memory, and 20 minutes on 8 processors. The next run is faster.

### What is tested, and what not

Wine shows that the programs start and work through Windows' own functions for files, registry, credentials and network, and that the installer does what it says. It cannot show what SmartScreen, Smart App Control or a virus scanner says, how the app looks with the graphics driver of a real computer, or that a sign-in opens the browser there. The Linux systems run without a real desktop, so the menu entry is checked by its rules and not by eye.

## The list of downloads

`latest.json` is what the website and `trunk update --check` read:

```json
{
  "version": "1.0.0",
  "date": "2026-12-27",
  "notes": "https://github.com/engacademi/trunk/releases/tag/v1.0.0",
  "downloads": [
    { "system": "windows", "label": "Installer", "note": "For Windows 10 and 11. Needs no administrator rights.", "url": "https://github.com/engacademi/trunk/releases/download/v1.0.0/trunk-1.0.0-windows-x86_64-setup.exe", "size": 10979343, "sha256": "…" }
  ]
}
```

The website translates `label` and `note`, so whoever changes one in `packaging/packages.py` changes it in the website's language files too. `date` is the day of the commit.

## The website's converters

`crates/files/src/circuit.js` is built from the website's own code, so that a file made on a computer is the file the website makes. When `lib/trunk-files` or `lib/compare` changes there, build it anew:

```sh
cd ../engacademi_web/_front/engacademy-fe && npm ci
node scripts/build-trunk-files.mjs ../../../trunk/crates/files/src/circuit.js
```

`packaging/release.sh` builds it again and compares, when the website is at `../engacademi_web` or where `WEBSITE` says. It says so when it could not. When files come out differently than before, [raise the version and the two checksums](../crates/files/README.md#circuits).

## The 3D engine

Trunk makes STEP files with the command line program of [SolidCraft](https://github.com/tangency-labs/solidcraft) 0.42.0, which it fetches once for a computer. The official archive has the whole CAD application beside it, 172 MB. `packaging/steps.sh engine` packs the one program and its licences into an archive of 52 MB for each system, checks that every file is the official one byte for byte, and compares size and SHA-256 with the ones that `crates/files/src/engine.rs` expects. Trunk asks for ours first and for the official one when ours is not there. Both are checked before anything in them runs.

The archives lie on release 1.0.0. They are only made again for another version of SolidCraft, and then get the address of that release in `engine.rs`. Do not delete that release: every Trunk that knows its address looks there.

**What the licence asks of us.** SolidCraft is under the MIT or the Apache 2.0 licence, as one chooses. Whoever passes it on has to pass on the licence, the notice with the names of its authors, and the licences of the software inside it. All of them are in the archive, with a note that says where it comes from, that Eng Academi packed it, and that nothing in it is changed. SolidCraft's name, logo and look are under a licence of their own (`LICENSE-BRAND` in its repository): they may be passed on as a part of SolidCraft, and not be used in or for another product. We pass on SolidCraft's own program unchanged and under its own name, and use none of these in Trunk.

## Trunk's own licence

[LICENSE.md](../LICENSE.md) is the Functional Source License 1.1 with Apache 2.0 as its future licence, in the official words. A release needs no work for it: `packaging/notices.py` puts the text at the beginning of `LICENSES.txt`, which is in every package, and two years after a version came out Apache 2.0 applies to it by itself.

The owner of the code can choose a more open licence at any time, also for versions that are out. A stricter one counts only for versions that come later.

## Signing

Trunk's Windows files are not signed yet. Windows therefore warns about them, and [the installation guide](INSTALL.md#what-windows-says) says what people see. A signature shows who made the file. It does not end the warning at once: that takes some weeks and enough downloads, with any certificate. The exception is the Microsoft Store.

| Way | Costs | What it takes |
| --- | --- | --- |
| Azure Artifact Signing (formerly Trusted Signing) | US$9.99 a month for 5,000 signatures | A paid Azure subscription, and Microsoft's check of the company or, in Canada and the USA, of a person, whose name is then shown as the publisher |
| A certificate from a certificate authority (OV) | about US$150 to 300 a year | Papers of the registered company, 1 to 7 working days. The key is on a USB stick or in the seller's cloud |
| The same with more papers (EV) | from about US$290 a year | Gives no more trust than OV since 2024 |
| Microsoft Store | free | An MSIX package. The Store signs it, and Windows does not warn |

**Azure for a young company.** Microsoft's pages do not agree on how old a company has to be. [One](https://learn.microsoft.com/en-us/windows/msix/package/signing-package-overview) asks organisations for three years of tax history. The [quickstart](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart) of May 2026 accepts organisations in Canada and names no age: it asks for a paper of the company from the last twelve months, such as the articles of incorporation, and for an e-mail address on the company's own domain, and takes 1 to 30 business days. If the company is refused, a person in Canada can sign as an individual developer. Windows then shows that person's name and not the company's.

Looked up on December 27, 2026 at [Microsoft's comparison](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options), [Azure's price list](https://prices.azure.com/api/retail/prices?$filter=productName%20eq%20%27Trusted%20Signing%27), [ssldragon.com](https://www.ssldragon.com/ssl-certificates/code-signing/) and [ssl.com](https://www.ssl.com/certificates/code-signing/buy/). A certificate lasts at most 458 days.

With any of the first three, two settings are enough. [jsign](https://ebourg.github.io/jsign/) signs on Linux, so nothing else changes:

```sh
export TRUNK_SIGN=packaging/sign.sh

# Azure: the address of the region, the names of the account and of the certificate profile, and a token of one hour
export TRUNK_CERTIFICATE="--storetype TRUSTEDSIGNING --keystore eus.codesigning.azure.net --alias ACCOUNT/PROFILE"
export TRUNK_CERTIFICATE_PASSWORD=$(az account get-access-token --resource https://codesigning.azure.net --query accessToken -o tsv)

# or a certificate in the cloud of SSL.com. Others: --storetype DIGICERTONE, YUBIKEY, ETOKEN and so on
export TRUNK_CERTIFICATE="--storetype ESIGNER --alias CREDENTIAL"
export TRUNK_CERTIFICATE_PASSWORD="USER|PASSWORD|SECRET"

packaging/release.sh --packages
```

It signs both programs, the uninstaller and the installer. A signature holds the time, so signed files differ from one computer to the next: compare the unsigned ones first, then sign on one computer. Keep the password out of files and out of the shell's history.

## A Mac version

It is planned and there is no package for it. `mac` keeps the code compiling. What is missing is a Mac to build and try it on, an Apple developer account for signing and notarizing, and a `.dmg`.
