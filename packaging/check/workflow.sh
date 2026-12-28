#!/bin/sh
# A first day with an installed Trunk, checked at every step:   workflow.sh VERSION PROGRAM...
# PROGRAM can be several words, such as: wine C:/Trunk/trunk.exe
# With SERVICE=ADDRESS it also signs in there, pushes and pulls. That takes a build with development-api.
set -eu
version=$1
shift
examples=$(cd "$(dirname "$0")/../../examples/compare" && pwd)
room=$(mktemp -d)
trap 'rm -rf "$room"' EXIT
cd "$room"
unset TRUNK_TOKEN TRUNK_API_URL
export NO_COLOR=1 BROWSER=true

# Runs one command of Trunk, which has to succeed, and keeps what it says.
ok() {
    if ! $program "$@" > "$room/said" 2> "$room/told"; then
        echo "trunk $* failed:" >&2
        cat "$room/said" "$room/told" >&2
        exit 1
    fi
}
says() {
    tr -d '\r' < "$room/said" | grep -qF -- "$1" && return
    echo "expected \"$1\", but it says:" >&2
    cat "$room/said" "$room/told" >&2
    exit 1
}
same() {
    cmp "$1" "$2" || exit 1
}
program=$*

ok --version
says "trunk $version"
ok help
says "Copy a project to this computer"

mkdir ada && cd ada
ok init
ok identity "Ada Engineer" ada@example.org
cp "$examples/main/filter.easim.json" "$examples/main/drive.vcd" .
printf 'low pass\nV1 in 0 AC 1\nR1 in out 1k\nC1 out 0 100n\n.ac dec 10 10 100k\n.end\n' > lowpass.cir
cp lowpass.cir ../first.cir
ok commit -m "First version"
says "3 files changed"
ok branch lower-cutoff
ok switch lower-cutoff
sed 's/100n/220n/' ../first.cir > lowpass.cir
ok commit -m "Lower cutoff"
ok switch main
same lowpass.cir ../first.cir
echo "Measured on Friday" > "notes é.txt"
ok commit -m "Notes"
ok merge lower-cutoff
grep -q 220n lowpass.cir
ok compare HEAD~1 HEAD
says lowpass.cir
ok log
says "Lower cutoff"
ok export-file lower-cutoff~1 lowpass.cir --output ../again.cir
same ../again.cir ../first.cir
ok status
says "On main"
echo "On this computer alone: works"

if [ -z "${SERVICE:-}" ]; then
    # What people install talks to Eng Academi and to nobody else.
    if TRUNK_API_URL=http://127.0.0.1:9 TRUNK_TOKEN=x TRUNK_WAIT=1 $program project list > "$room/said" 2>&1; then
        echo "This build talks to any address." >&2
        exit 1
    fi
    says "only talks to the Eng Academi service"
    exit
fi

export TRUNK_API_URL="$SERVICE" TRUNK_WAIT=20
ok auth login
says "Signed in as reviewer"
session="$HOME/.local/share/Eng Academi/Trunk/session-development.json"
[ ! -e "$session" ] || [ "$(stat -c %a "$session")" = 600 ]
ok link motor
ok push
cd ..
ok clone motor bo
cd bo
ok identity "Bo Reviewer" bo@example.org
# The circuit arrives as the file that KiCad opens: the converters work in this build.
grep -q "(kicad_sch" filter.kicad_sch
same drive.vcd ../ada/drive.vcd
echo "Checked by Bo" >> "notes é.txt"
ok commit -m "Checked"
ok push
cd ../ada
ok pull
grep -q "Checked by Bo" "notes é.txt"
ok compare
ok auth logout
echo "With the service: signed in, pushed, cloned, pulled and signed out"
