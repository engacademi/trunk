#!/bin/bash
# Installs what packaging/release.sh needs on Debian 12 or Ubuntu 22.04 and later:  sudo packaging/computer.sh
# Rust comes from https://rustup.rs, for the person who runs release.sh. packaging/Dockerfile does both.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
packages=(
    # Rust's linker, the scripts and the tests
    build-essential ca-certificates curl git python3 xz-utils zstd
    # Windows programs, their installer, and Wine to try both
    gcc-mingw-w64-x86-64 nsis wine wine64
    # For packaging/sign.sh
    default-jre-headless
    # Linux packages, and the clean systems in which they are tried
    debootstrap desktop-file-utils squashfs-tools
    # A screen for the app
    imagemagick libegl1 libgl1 libgl1-mesa-dri libx11-xcb1 libxcursor1 libxi6 libxkbcommon-x11-0 libxrandr2 xdotool xvfb
)
apt-get update -q
apt-get install -q -y --no-install-recommends "${packages[@]}"
