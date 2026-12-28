#!/bin/bash
# Tests Trunk and makes every package of a release, from the last commit of this checkout. Everything ends in dist/.
#
#   packaging/release.sh                   tests, packages, and a trial of each package
#   packaging/release.sh --packages        only the packages and their trials, when this commit passed the tests before
#   packaging/release.sh --without TEST    leaves out a test that this computer cannot run. Can be given several times
#   packaging/release.sh --here            uses the programs of this computer, also where there is Docker
#
# With Docker it all happens on the computer that packaging/Dockerfile describes, and the same commit gives the same
# files wherever it runs. Without Docker it uses what is installed here, which packaging/computer.sh brings on Debian and
# Ubuntu. It takes about 20 minutes on 8 processors, and needs 30 GB of disk and 8 GB of memory.
# docs/RELEASING.md says what comes before and after.
set -euo pipefail
repository=$(cd "$(dirname "$0")/.." && pwd)
output=$repository/dist

usage() {
    sed -n '2,/^set /p' "$0" | sed '$d; s/^# \{0,1\}//'
    exit "$1"
}
sources=(style lint tests long_tests mac script wine_tests)
packages=(service windows try_windows linux try_linux announce)
steps=("${sources[@]}" "${packages[@]}")
without="" docker=yes
command -v docker > /dev/null && docker info > /dev/null 2>&1 || docker=no
while [ $# -gt 0 ]; do
    case $1 in
    --packages) steps=("${packages[@]}") ;;
    --without) without="$without ${2:?which test?}" && shift ;;
    --here) docker=no ;;
    --help | -h) usage 0 ;;
    *) usage 2 >&2 ;;
    esac
    shift
done

commit=$(git -C "$repository" rev-parse --short HEAD)
date=$(git -C "$repository" log -1 --format=%ct)
[ -z "$(git -C "$repository" status --porcelain)" ] ||
    echo "Changes that are not committed are not in these packages. They are made from $commit."
rm -rf "$output"
mkdir -p "$output/logs"

# Everything runs in a copy of the commit. Its files are as new as this moment, so Cargo sees every change since the
# last time.
if [ $docker = yes ]; then
    echo "Making the computer of packaging/Dockerfile. The first time takes some minutes."
    git -C "$repository" archive HEAD packaging | tar -xmC "$(mktemp -d "$output/computer.XXXX")"
    docker build -q -t trunk-release "$output"/computer.*/packaging
    rm -rf "$output"/computer.*
    # Its target folder stays in a volume, for the next time.
    computer=$(docker create -v trunk-release:/work trunk-release sleep infinity)
    trap 'docker rm -f "$computer" > /dev/null' EXIT
    docker start "$computer" > /dev/null
    git -C "$repository" archive --prefix=source/ HEAD | docker cp - "$computer:/"
    docker exec -u root "$computer" sh -c 'mkdir -p /out && chown -R trunk /source /out /work && find /source -exec touch {} +'
    step() {
        local who=trunk
        [ "$1" = try_linux ] && who=root
        docker exec -u $who -w /source -e WORK=/work -e OUTPUT=/out -e SOURCE_DATE_EPOCH="$date" \
            -e SKIP_TESTS="$without" -e TRUNK_SIGN -e TRUNK_CERTIFICATE -e TRUNK_CERTIFICATE_PASSWORD \
            "$computer" packaging/steps.sh "$1"
    }
    finish() { docker cp "$computer:/out/." "$output/" && docker cp "$computer:/work/pictures" "$output/"; }
else
    source=$repository/target/release-source
    rm -rf "$source" && mkdir -p "$source"
    git -C "$repository" archive HEAD | tar -xmC "$source"
    "$source/packaging/steps.sh" computer
    step() {
        local as=()
        [ "$1" = try_linux ] && [ "$(id -u)" != 0 ] && as=(sudo --preserve-env=PATH)
        "${as[@]}" env WORK="$repository/target/release-work" OUTPUT="$output" SOURCE_DATE_EPOCH="$date" SKIP_TESTS="$without" \
            "$source/packaging/steps.sh" "$1"
    }
    finish() { cp -r "$repository/target/release-work/pictures" "$output/"; }
fi

# The website is beside this repository and not on the other computer.
script() { WORK=$output/logs WEBSITE=${WEBSITE:-$repository/../engacademi_web} "$repository/packaging/steps.sh" script; }

for name in "${steps[@]}"; do
    printf '%-12s ' "$name"
    log=$output/logs/$name.txt since=$SECONDS run=step
    [ "$name" = script ] && run=script
    if ! $run "$name" > "$log" 2>&1 < /dev/null; then
        printf 'failed after %s seconds. The end of %s:\n\n' $((SECONDS - since)) "$log"
        tail -n 40 "$log"
        exit 1
    fi
    printf '%s seconds\n' $((SECONDS - since))
    sed -n 's/^Note: /             /p' "$log"
done
finish
echo
echo "Trunk $(sed -n 's/^  "version": "\(.*\)",$/\1/p' "$output/latest.json") from commit $commit is in $output:"
(cd "$output" && sha256sum -c --quiet SHA256SUMS && cat SHA256SUMS && ls -l trunk* | awk '{ printf "%10d bytes  %s\n", $5, $NF }')
echo "Look at $output/pictures. docs/RELEASING.md says how to publish the files."
