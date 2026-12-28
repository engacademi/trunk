#!/bin/bash
# The steps of a release, each on its own:   packaging/steps.sh STEP...
# packaging/release.sh runs all of them in a copy of one commit. They need what packaging/computer.sh installs.
set -euo pipefail
source=$(cd "$(dirname "$0")/.." && pwd)
cd "$source"

WORK=${WORK:-$source/target/release-steps}    # everything that is only needed on the way
OUTPUT=${OUTPUT:-$source/dist}                # the packages
mkdir -p "$WORK" "$OUTPUT"
# Every date in a package is the date of the commit.
SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}
export SOURCE_DATE_EPOCH CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$WORK/target} CARGO_INCREMENTAL=0
version=$(sed -n '/^\[workspace.package\]/,/^$/s/^version = "\(.*\)"/\1/p' Cargo.toml)
# The compiler that every release is made with, whichever else is the usual one here
rust=$(cat packaging/rust-version)
case $(rustc --version 2> /dev/null) in
"rustc $rust "*) ;;
*) export RUSTUP_TOOLCHAIN=$rust ;;
esac

LINUX=x86_64-unknown-linux-gnu
WINDOWS=x86_64-pc-windows-gnu
MAC=aarch64-apple-darwin
# The oldest glibc that the Linux programs run with: Debian 10, Ubuntu 18.10, RHEL 8 and everything after them.
GLIBC=2.28

# zlib goes into the programs, also where the computer has its own.
export LIBZ_SYS_STATIC=1
# The programs do not say in which folder they were built, so that the folder makes no difference.
crates=${CARGO_HOME:-$HOME/.cargo}/registry/src
rust_flags="--remap-path-prefix=$source=/trunk --remap-path-prefix=$crates=/crates"
c_flags="-ffile-prefix-map=$source=/trunk -ffile-prefix-map=$crates=/crates -ffile-prefix-map=$CARGO_TARGET_DIR=/target"

# Whether this computer has what the other steps call
computer() {
    local missing=() program
    for program in rustup cc git python3 gzip xz x86_64-w64-mingw32-gcc makensis wine debootstrap desktop-file-validate \
        mksquashfs Xvfb xdotool import; do
        command -v $program > /dev/null || missing+=("$program")
    done
    if [ ${#missing[@]} != 0 ]; then
        echo "This computer does not have: ${missing[*]}"
        echo "On Debian and Ubuntu, sudo packaging/computer.sh installs all but rustup, which is at https://rustup.rs."
        return 1
    fi
    rustup toolchain install "${RUSTUP_TOOLCHAIN:-$(rustup show active-toolchain | cut -d' ' -f1)}" --profile minimal \
        --no-self-update -c clippy,rustfmt -t $WINDOWS,$MAC
}

# Zig and what else no distribution has
tools() {
    local folder
    folder=$(python3 packaging/tools.py)
    export PATH=$folder/bin:$PATH
}

# ---- The source ----

style() { cargo fmt --all --check; }
# What is only for Windows is never compiled by the first of these.
lint() {
    local target
    for target in $LINUX $WINDOWS; do
        cargo clippy --locked --workspace --all-targets --all-features --target $target -- -D warnings
    done
}
# SKIP_TESTS="name name" leaves out tests that this computer cannot run.
tests() {
    local skip=() name
    for name in ${SKIP_TESTS:-}; do skip+=(--skip "$name"); done
    cargo test --locked --workspace --all-features --no-fail-fast -- "${skip[@]}"
    # Without development-api, as people get it: it talks to Eng Academi and to nobody else.
    cargo test --locked --test account
}
# The app in a real window, 5 GB files, and the real 3D engine from its release.
long_tests() { cargo test --locked --all-features --test app --test large --test engine -- --ignored; }


# A Windows folder for Wine, with Git for Windows in its PATH
wine_room() {
    export WINEPREFIX=$WORK/wine WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml="
    WINEPATH="Z:$(python3 packaging/tools.py)/mingit-2.56.1/cmd"
    export WINEPATH
    wineboot -i
    wineserver -w
}
# The tests of the Windows build, without two of them: one reads a ZIP with Python, which is not in there, and in the other Git
# runs a hook with a pipe in it, which hangs in Wine, also when neither the hook nor the project has to do with Trunk.
# SKIP_WINE_TESTS has the names of more. A test program that takes longer than WINE_TEST_SECONDS hangs.
wine_tests() {
    local skip=(--skip a_zip_has_the_files_and_not_their_cards --skip stock_git_beside_it_stays_calm) name
    for name in ${SKIP_WINE_TESTS:-}; do skip+=(--skip "$name"); done
    wine_room
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER="timeout ${WINE_TEST_SECONDS:-1800} wine" \
        cargo test --locked --workspace --all-features --target $WINDOWS --no-fail-fast -- "${skip[@]}"
}

# The parts for a Mac keep compiling, although there is no package for it yet. Zig has the headers of its C library.
mac() {
    tools
    cargo-zigbuild check --locked --workspace --all-features --target $MAC
}

# The converters inside Trunk are the website's own, built into one script. WEBSITE is where its repository is.
script() {
    local site=${WEBSITE:-$source/../engacademi_web}/_front/engacademy-fe
    if ! command -v node > /dev/null || [ ! -d "$site/node_modules/esbuild" ]; then
        echo "Note: nobody compared the converters with the website. That takes Node, and the website's repository with its"
        echo "Note: packages beside this one, or in the folder that WEBSITE names."
        return
    fi
    (cd "$site" && node scripts/build-trunk-files.mjs "$WORK/circuit.js")
    cmp "$WORK/circuit.js" crates/files/src/circuit.js ||
        { echo "The website's converters have changed. docs/RELEASING.md says how to bring them here."; return 1; }
}

# ---- The programs ----

# Builds the programs twice: "testing" ones, which can talk to a service on this computer, and those that people get.
programs() { # SYSTEM TARGET CARGO-COMMAND...
    local system=$1 target=$2 ending="" flavour features
    shift 2
    [ "$system" = windows ] && ending=.exe
    for flavour in testing release; do
        features=desktop
        [ $flavour = testing ] && features=desktop,development-api
        "$@" --locked --profile dist --features $features --bins --target "$target"
        mkdir -p "$WORK/$system-$flavour"
        cp "$CARGO_TARGET_DIR/${target%.$GLIBC}/dist/trunk$ending" "$CARGO_TARGET_DIR/${target%.$GLIBC}/dist/trunk-gui$ending" "$WORK/$system-$flavour/"
    done
}

linux() {
    tools
    export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS=$rust_flags CFLAGS_x86_64_unknown_linux_gnu=$c_flags
    programs linux $LINUX.$GLIBC cargo-zigbuild build
    python3 packaging/check/programs.py linux "$WORK/linux-release" $GLIBC
    python3 packaging/notices.py $LINUX "$WORK/linux-notices"
    python3 packaging/packages.py linux "$WORK/linux-release" "$WORK/linux-notices" "$OUTPUT"
    desktop-file-validate packaging/linux/trunk.desktop
}

windows() {
    # Everything that is not a part of Windows is inside the programs, and they do not hold the time of the build.
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="$rust_flags -C target-feature=+crt-static -C link-arg=-Wl,--no-insert-timestamp"
    export CFLAGS_x86_64_pc_windows_gnu=$c_flags
    programs windows $WINDOWS cargo build
    python3 packaging/check/programs.py windows "$WORK/windows-release"
    sign "$WORK/windows-release/trunk.exe" "$WORK/windows-release/trunk-gui.exe"
    python3 packaging/notices.py $WINDOWS "$WORK/windows-notices"
    python3 packaging/packages.py windows "$WORK/windows-release" "$WORK/windows-notices" "$OUTPUT"
    sign "$OUTPUT/trunk-$version-windows-x86_64-setup.exe"
}

# The small archives of the 3D engine, and that they write the same STEP file as the official ones, byte for byte. Only for
# a new version of it, so release.sh leaves this one out.
engine() {
    python3 packaging/engine.py "$OUTPUT"
    TRUNK_ENGINE=$(echo "$OUTPUT"/solidcraft-cli-*-linux-x86_64.tar.zst) \
        cargo test --locked -p trunk-files --test models -- --include-ignored
    wine_room
    TRUNK_ENGINE=$(echo "$OUTPUT"/solidcraft-cli-*-windows-x86_64.tar.zst) CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine \
        cargo test --locked -p trunk-files --test models --target $WINDOWS -- --include-ignored
}

# TRUNK_SIGN is a command that signs the files after it, such as packaging/sign.sh. Without it nothing is signed.
sign() { [ -z "${TRUNK_SIGN:-}" ] || $TRUNK_SIGN "$@"; }

# ---- Trying them ----

# The small Eng Academi of the tests as a program, at which the packages sign in, push and pull
service() {
    cargo test --locked --features development-api --test service --no-run --message-format json > "$WORK/service.json"
    cp "$(sed -n 's/.*"executable":"\([^"]*\/service-[^"]*\)".*/\1/p' "$WORK/service.json")" "$WORK/service"
}
try_windows() { python3 packaging/check/windows.py "$version" "$OUTPUT" "$WORK/windows-testing" "$WORK/pictures"; }
# Enters other systems with chroot, so root runs this one. WORK and OUTPUT have to be the same as before.
try_linux() { python3 packaging/check/linux.py "$version" "$OUTPUT" "$WORK/linux-testing" "$WORK/pictures"; }

# The checksums, and the list of downloads for the website
announce() { python3 packaging/packages.py announce "$OUTPUT"; }

export TRUNK_SERVICE=$WORK/service
for step in "$@"; do $step; done
