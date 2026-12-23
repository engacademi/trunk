"""Export all review flows and their local assets for offline use."""
from pathlib import Path
import shutil
import sys
import zipfile


def export(destination):
    root = Path(__file__).resolve().parents[1]
    destination.mkdir(parents=True, exist_ok=True)
    # Preserve the source tree's relative links in both the directory and ZIP.
    for directory in ("design", "assets/brand"):
        shutil.copytree(root / directory, destination / directory, dirs_exist_ok=True)
    for legacy, page in (("Trunk-workspace.html", "design/mockup.html"),
                         ("desktop/index.html", "../design/desktop/index.html"),
                         ("index.html", "design/flows/index.html")):
        entry = destination / legacy
        entry.parent.mkdir(exist_ok=True)
        entry.write_text(f'<!doctype html><meta charset="utf-8"><title>Trunk</title>'
                         f'<meta http-equiv="refresh" content="0;url={page}">'
                         f'<a href="{page}">Open Trunk</a>', encoding="utf-8")
    for directory in ("", "desktop"):
        source = root / "design" / directory
        for preview in source.glob("*.png"):
            shutil.copy2(preview, destination / directory / preview.name)
    (destination / "README.md").write_text(
        "# Trunk mockups\n\n[Desktop flow catalog](design/flows/index.html) · "
        "[Bulleted user flows](design/USER_FLOWS.md) · [Desktop comparison](design/desktop/index.html) · "
        "[Website proposal](design/mockup.html)\n", encoding="utf-8")
    archive = destination.parent / "Trunk-design-mockups.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as out:
        for name in ("README.md", "index.html", "design", "assets/brand"):
            item = destination / name
            for file in sorted(item.rglob("*")) if item.is_dir() else [item]:
                if file.is_file():
                    out.write(file, file.relative_to(destination))


if __name__ == "__main__":
    export(Path(sys.argv[1]).resolve())
