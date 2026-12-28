#!/bin/sh
# Inside a clean Debian or Ubuntu, for packaging/check/linux.py:   room.sh PART VERSION
# /trunk has the packages and the check of a first day. Everything except apt runs as ada, who may change nothing.
set -eu
version=$2
export DEBIAN_FRONTEND=noninteractive
case $1 in
server)
    # Without what only the app needs, as on a computer without a screen
    apt-get install -q -y --no-install-recommends "/trunk/trunk_${version}_amd64.deb"
    test "$(command -v trunk)" = /usr/bin/trunk
    ;;
desktop)
    apt-get remove -q -y trunk
    for left in /usr/bin/trunk /usr/bin/trunk-gui /usr/share/doc/trunk /usr/share/applications/trunk.desktop; do
        test ! -e $left || { echo "$left is still there"; exit 1; }
    done
    apt-get install -q -y "/trunk/trunk_${version}_amd64.deb"
    ;;
workflow)
    # What signs in at the service of the tests is the same program with development-api. There is no keyring in here, so
    # the session is a file, and nobody else may read it.
    SERVICE="" sh /trunk/packaging/check/workflow.sh "$version" trunk
    sh /trunk/packaging/check/workflow.sh "$version" /trunk/testing/trunk
    ;;
archives)
    cd "$HOME"
    tar -xzf "/trunk/trunk-$version-linux-x86_64.tar.gz"
    mkdir -p .local
    cp -r "trunk-$version-linux-x86_64/bin" "trunk-$version-linux-x86_64/share" .local/
    test "$(.local/bin/trunk --version)" = "trunk $version"
    cmp .local/bin/trunk /usr/bin/trunk
    cmp .local/bin/trunk-gui /usr/bin/trunk-gui
    cp "/trunk/trunk-$version-linux-x86_64.AppImage" Trunk.AppImage
    chmod +x Trunk.AppImage
    ln -s "$HOME/Trunk.AppImage" .local/bin/trunk-from-image
    mkdir -p images && ln -s "$HOME/Trunk.AppImage" images/trunk
    export APPIMAGE_EXTRACT_AND_RUN=1 # there is no FUSE in a room
    test "$(./Trunk.AppImage --version)" = "trunk $version"
    test "$(images/trunk --version)" = "trunk $version"
    sh /trunk/packaging/check/workflow.sh "$version" "$HOME/images/trunk"
    ;;
remove)
    apt-get remove -q -y trunk
    test -z "$(find /usr -name '*trunk*' ! -path '*/dpkg/*')" || { find /usr -name '*trunk*'; exit 1; }
    ;;
esac
