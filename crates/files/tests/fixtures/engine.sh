#!/bin/sh
# Stands in for SolidCraft's program where a test needs no real geometry:
#   run --in FILE --out FILE --quiet
#   eval --in FILE --json-out FILE
here=${0%/*}
case $1 in
eval)
    echo '{"bodies": [{"name": "bracket", "volume_mm3": 30429.2, "area_mm2": 9114.1}]}' >"$5"
    ;;
run)
    case $3 in
    *.step)
        # A design that is nothing but this STEP file.
        {
            printf '{"format": "solidcraft/57", "name": "input", "units": "mm", "params": [], "features": [{"id": 3, "name": "input", "type": "import", "file": "input.step", '
            printf '"components": [{"name": "bracket", "transform": [[1.0,0.0,0.0,0.0],[0.0,1.0,0.0,0.0],[0.0,0.0,1.0,0.0],[0.0,0.0,0.0,1.0]], "bodies": [0]}], "step": "'
            sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' "$3" | awk '{printf "%s\\n", $0}'
            printf '"}]}'
        } >"$5"
        ;;
    *)
        cp "$3" "$here/given.json"
        cp "$here/made.step" "$5"
        ;;
    esac
    ;;
esac
