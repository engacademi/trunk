//! Stock Git beside large files. It leaves the ones alone that have a card, but a new one it would put into the history as
//! a whole. A hook of Git stops the commit then and says what to do instead.
use super::*;

/// The first line after `#!/bin/sh`, by which the hook is known. Whoever writes a hook of their own keeps it.
const MARK: &str = "# Trunk keeps large files beside the history.";

/// Only what Git itself brings, on every system: a shell and Git. The endings are those of light designs.
fn hook() -> String {
    format!(
        r#"#!/bin/sh
{MARK} Git would put this commit's into it.
base=$(git rev-parse --verify --quiet HEAD || git hash-object -t tree /dev/null)
large=$(git diff-index --cached -r --no-renames --diff-filter=AMT "$base" |
    sed 's/^:[0-7]* [0-7]* [0-9a-f]* \([0-9a-f]*\) [A-Z]	/\1 /' |
    git cat-file --batch-check='%(objectsize) %(rest)' |
    while read -r size name; do
        case "$name" in
        *.easim.json | *.eapcb.json | *.eacad.json | *.eadesign.json | *.eamat.json | *.eawave.json | *.eafigure.json | *.studies.json) most={LIGHT} ;;
        *) most={most} ;;
        esac
        [ "$size" -gt "$most" ] 2>/dev/null && printf '  %s\n' "$name"
    done)
if [ -n "$large" ]; then
    printf 'Git would put these large files into the history, where they stay for good:\n%s\n' "$large" >&2
    printf 'Save them with trunk commit -m TEXT instead. Trunk keeps them beside the history.\n' >&2
    exit 1
fi
"#,
        most = LARGE - 1
    )
}

/// Whether this hook is the one below. Trunk makes cards by itself and does not need it.
pub(crate) fn is_ours(path: &Path) -> bool {
    path.ends_with("pre-commit")
        && fs::read(path).is_ok_and(|text| String::from_utf8_lossy(&text).contains(MARK))
}

impl Project {
    /// Put the hook into a folder that has large files. A folder with hooks of its own keeps those, and one that cannot be
    /// written goes without.
    pub(super) fn guard(&self) {
        if self
            .repo
            .config()
            .is_ok_and(|config| config.get_entry("core.hooksPath").is_ok())
        {
            return;
        }
        let folder = self.repo.commondir().join("hooks");
        let path = folder.join("pre-commit");
        let text = hook();
        let old = fs::read(&path);
        if old
            .as_ref()
            .is_ok_and(|old| old == text.as_bytes() || !is_ours(&path))
        {
            return;
        }
        let write = || -> std::io::Result<()> {
            fs::create_dir_all(&folder)?;
            fs::write(&path, &text)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
            }
            Ok(())
        };
        write().ok();
    }
}
