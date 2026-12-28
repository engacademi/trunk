#!/bin/bash
# Signs the files after it, with whatever certificate jsign can use. packaging/release.sh calls it for the two Windows
# programs, their uninstaller and the installer when TRUNK_SIGN names it. docs/RELEASING.md#signing has the rest.
#
#   export TRUNK_SIGN=packaging/sign.sh
#   export TRUNK_CERTIFICATE="--storetype TRUSTEDSIGNING --keystore eus.codesigning.azure.net --alias ACCOUNT/PROFILE"
#   export TRUNK_CERTIFICATE_PASSWORD=...
set -euo pipefail
: "${TRUNK_CERTIFICATE:?says which certificate, see docs/RELEASING.md}" "${TRUNK_CERTIFICATE_PASSWORD:?opens the certificate}"
export TRUNK_CERTIFICATE_PASSWORD
here=$(cd "$(dirname "$0")" && pwd)
jsign=$(python3 "$here/tools.py")/jsign-7.5.jar
# Azure brings its own clock. With another certificate the signature takes the time from DigiCert, which is free, so that
# it is good for as long as the file exists and not only as long as the certificate.
clock=()
[[ $TRUNK_CERTIFICATE == *TRUSTEDSIGNING* || $TRUNK_CERTIFICATE == *--tsaurl* ]] ||
    clock=(--tsaurl http://timestamp.digicert.com --tsmode RFC3161)
# shellcheck disable=SC2086 # several words on purpose
java -jar "$jsign" $TRUNK_CERTIFICATE --storepass env:TRUNK_CERTIFICATE_PASSWORD "${clock[@]}" --alg SHA-256 --replace \
    --name Trunk --url https://www.engacademi.org/trunk "$@"
