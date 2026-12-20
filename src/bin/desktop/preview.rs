use eframe::egui;
use image::ImageReader;
use std::{
    io::{Cursor, Read},
    path::Path,
    process::Stdio,
};
use trunk::local::git_command;

const FILE_LIMIT: usize = 8 * 1024 * 1024;

// Every argument comes from the app or Git's ref/object listing. Object reads
// use the immutable IDs in the diff, even if another checkout moves a branch.
pub(super) fn read_git(root: &Path, args: &[&str], limit: usize) -> Result<Vec<u8>, String> {
    let mut child = git_command(root)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > limit {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    read.map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err(
            "Comparison exceeds the desktop preview limit. Use trunk compare for a summary.".into(),
        );
    }
    if !status.success() {
        return Err(format!("Git could not read {}.", args[0]));
    }
    Ok(bytes)
}

#[derive(Clone)]
pub struct Branch {
    pub name: String,
    pub id: String,
    pub current: bool,
    pub remote: bool,
}

pub fn linked_project(root: &Path) -> Result<Option<String>, String> {
    let output = git_command(root)
        .args(["config", "--local", "--get", "trunk.projectUrl"])
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.code() == Some(1) {
        return Ok(None);
    }
    if !output.status.success() {
        return Err("Could not read the project connection.".into());
    }
    let value = String::from_utf8_lossy(&output.stdout);
    Ok(url::Url::parse(value.trim())
        .ok()
        .and_then(|u| u.path_segments()?.nth_back(1).map(str::to_owned)))
}

pub fn branches(root: &Path) -> Result<Vec<Branch>, String> {
    let bytes = read_git(
        root,
        &[
            "for-each-ref",
            "--format=%(HEAD)%09%(refname)%09%(objectname)",
            "refs/heads",
            "refs/remotes/trunk",
        ],
        256 * 1024,
    )?;
    String::from_utf8(bytes)
        .map_err(|_| "Desktop branch labels require UTF-8.".to_owned())?
        .lines()
        .map(|line| {
            let mut fields = line.split('\t');
            let current = fields.next() == Some("*");
            let full = fields.next().ok_or("Missing branch name")?;
            let remote = full.starts_with("refs/remotes/");
            let name = full.strip_prefix("refs/heads/").unwrap_or(full).to_owned();
            let id = fields.next().ok_or("Missing revision")?.to_string();
            Ok(Branch {
                name,
                id,
                current,
                remote,
            })
        })
        .collect()
}

pub fn unresolved(root: &Path) -> Result<Option<Vec<String>>, String> {
    let status = git_command(root)
        .args(["rev-parse", "--verify", "--quiet", "MERGE_HEAD"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if status.code() == Some(1) {
        return Ok(None);
    }
    if !status.success() {
        return Err("Could not read the merge state.".into());
    }
    let bytes = read_git(
        root,
        &["diff", "--name-only", "--diff-filter=U", "-z", "--"],
        512 * 1024,
    )?;
    let files = bytes
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|path| {
            std::str::from_utf8(path)
                .map(str::to_owned)
                .map_err(|_| "Use the terminal to resolve non-UTF-8 file names.".to_string())
        })
        .collect::<Result<_, _>>()?;
    Ok(Some(files))
}

#[derive(Clone)]
pub struct Change {
    pub path: String,
    pub kind: String,
    pub before: String,
    pub after: String,
}

pub fn changes(root: &Path, base: &str, head: &str) -> Result<Vec<Change>, String> {
    let bytes = read_git(
        root,
        &[
            "diff-tree",
            "--raw",
            "-z",
            "--no-renames",
            "--no-abbrev",
            "-r",
            base,
            head,
            "--",
        ],
        2 * 1024 * 1024,
    )?;
    let mut fields = bytes.split(|&byte| byte == 0);
    let mut rows = Vec::new();
    while let Some(header) = fields.next().filter(|s| !s.is_empty()) {
        let header = std::str::from_utf8(header).map_err(|e| e.to_string())?;
        let parts: Vec<_> = header.split_ascii_whitespace().collect();
        if parts.len() != 5 {
            return Err("Unexpected Git diff record".into());
        }
        let path = String::from_utf8_lossy(fields.next().ok_or("Missing diff path")?).into_owned();
        rows.push(Change {
            path,
            kind: parts[4].to_owned(),
            before: parts[2].to_owned(),
            after: parts[3].to_owned(),
        });
    }
    Ok(rows)
}

pub enum Preview {
    Document(super::formats::Document),
    Cad(super::cad::Document),
    Objects(super::scene::Scene),
    Absent,
    Note(String),
    Text(String),
    Pixels(egui::ColorImage),
    Sheet(super::sheets::Table),
}

fn blob(root: &Path, id: &str, path: &str) -> Result<Preview, String> {
    if id.bytes().all(|b| b == b'0') {
        return Ok(Preview::Absent);
    }
    let size = read_git(root, &["cat-file", "-s", id], 64)?;
    let size: usize = String::from_utf8_lossy(&size)
        .trim()
        .parse()
        .map_err(|_| "Unexpected object size")?;
    let detail = format!("{size} bytes\nObject {}", &id[..12]);
    if size > FILE_LIMIT {
        return Ok(Preview::Note(format!("{detail}\nPreview limit is 8 MiB.")));
    }
    let bytes = read_git(root, &["cat-file", "blob", id], FILE_LIMIT)?;
    let extension = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if super::cad::supported(path) {
        return super::cad::parse(path, &bytes).map(Preview::Cad);
    }
    if extension == "json" {
        if let Some(scene) = super::schematic::standalone_digital(&bytes) {
            return scene.map(Preview::Objects);
        }
    }
    if super::scene::priority(path) < 2 {
        match super::scene::parse(path, &bytes) {
            Ok(scene) => return Ok(Preview::Objects(scene)),
            Err(message) if extension == "stl" => {
                if let Some(doc) = super::formats::inspect(path, &bytes) {
                    return doc.map(Preview::Document);
                }
                if !bytes.contains(&0) {
                    if let Ok(source) = std::str::from_utf8(&bytes) {
                        if !source
                            .trim_start()
                            .get(..5)
                            .is_some_and(|start| start.eq_ignore_ascii_case("solid"))
                            && !source
                                .chars()
                                .any(|ch| ch.is_control() && !ch.is_whitespace())
                        {
                            let mut doc = super::formats::Document::new("Stimulus source");
                            doc.field("Lines", source.lines().count().to_string());
                            doc.excerpt(source);
                            return Ok(Preview::Document(doc));
                        }
                    }
                }
                return Err(message);
            }
            Err(message) => return Err(message),
        }
    }
    if raster_format(path) {
        let mut reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let image = reader
            .decode()
            .map_err(|e| format!("Image preview unavailable: {e}"))?;
        let image = if image.width() > 800 || image.height() > 560 {
            image.thumbnail(800, 560)
        } else {
            image
        }
        .into_rgba8();
        return Ok(Preview::Pixels(egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            &image,
        )));
    }
    if table_format(path) {
        if bytes.contains(&0) {
            return Ok(Preview::Note(
                "CSV encoding unsupported. Export as UTF-8.".into(),
            ));
        }
        return if extension == "tsv" {
            super::sheets::parse_delimited(&bytes, b'\t')
        } else {
            super::sheets::parse(&bytes)
        }
        .map(Preview::Sheet);
    }
    if let Some(doc) = super::formats::inspect(path, &bytes) {
        return doc.map(Preview::Document);
    }
    if !bytes.contains(&0) {
        if let Ok(text) = std::str::from_utf8(&bytes) {
            let mut excerpt: String = text
                .lines()
                .take(100)
                .map(|l| l.chars().take(240).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n");
            if excerpt.len() < text.trim_end().len() {
                excerpt.push_str("\n… (preview truncated)");
            }
            return Ok(Preview::Text(excerpt));
        }
    }
    Ok(Preview::Note(format!("{detail}\nBinary artifact")))
}

pub(super) fn raster_format(path: &str) -> bool {
    let extension = Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "ppm" | "gif" | "bmp"
    )
}

pub(super) fn table_format(path: &str) -> bool {
    matches!(
        Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("csv" | "tsv")
    )
}

pub fn previews(root: &Path, change: &Change) -> [Preview; 2] {
    [&change.before, &change.after]
        .map(|id| blob(root, id, &change.path).unwrap_or_else(Preview::Note))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_committed_blobs_for_added_changed_and_deleted_artifacts() {
        use std::{
            fs,
            time::{SystemTime, UNIX_EPOCH},
        };
        let root = std::env::temp_dir().join(format!(
            "trunk-preview-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let run = |args: &[&str]| {
            trunk::local::execute(&root, &args.iter().map(Into::into).collect::<Vec<_>>()).unwrap()
        };
        run(&["init"]);
        run(&["identity", "engacademi", "admin@engacademi.org"]);
        fs::write(root.join("design.step"), b"old geometry").unwrap();
        fs::write(root.join("obsolete.bin"), [0, 255]).unwrap();
        run(&["commit", "-m", "baseline"]);
        run(&["branch", "alt"]);
        run(&["switch", "alt"]);
        fs::remove_file(root.join("obsolete.bin")).unwrap();
        fs::write(root.join("design.step"), b"new geometry").unwrap();
        fs::write(root.join("response.csv"), b"time_s,volts\n0,0\n1,1\n").unwrap();
        let image = image::RgbImage::from_pixel(8, 6, image::Rgb([20, 60, 120]));
        image.save(root.join("render.png")).unwrap();
        run(&["commit", "-m", "revision"]);
        fs::write(root.join("design.step"), b"uncommitted geometry").unwrap();
        let refs = branches(&root).unwrap();
        let base = &refs.iter().find(|r| r.name == "main").unwrap().id;
        let head = &refs.iter().find(|r| r.current).unwrap().id;
        let diff = changes(&root, base, head).unwrap();
        let get = |path| previews(&root, diff.iter().find(|c| c.path == path).unwrap());
        assert!(
            matches!(get("design.step"), [Preview::Text(a),Preview::Text(b)] if a == "old geometry" && b == "new geometry")
        );
        assert!(
            matches!(get("obsolete.bin"), [Preview::Document(a), Preview::Absent] if a.value("File bytes")==Some("2") && a.value("Header bytes")==Some("00 FF"))
        );
        assert!(
            matches!(get("response.csv"), [Preview::Absent, Preview::Sheet(t)] if t.row_count() == 3)
        );
        assert!(
            matches!(get("render.png"), [Preview::Absent, Preview::Pixels(img)] if img.size == [8,6])
        );
        assert_eq!(unresolved(&root).unwrap(), None);
        run(&["commit", "-m", "Another alternative"]);
        run(&["switch", "main"]);
        fs::write(root.join("design.step"), b"changed baseline").unwrap();
        run(&["commit", "-m", "Update baseline"]);
        assert!(trunk::local::execute(&root, &["merge".into(), "alt".into()]).is_err());
        assert_eq!(
            unresolved(&root).unwrap(),
            Some(vec!["design.step".to_owned()])
        );
        fs::write(root.join("design.step"), b"reviewed geometry").unwrap();
        run(&["resolve", "--", "design.step"]);
        assert_eq!(unresolved(&root).unwrap(), Some(Vec::new()));
        run(&["merge", "--continue"]);
        assert_eq!(unresolved(&root).unwrap(), None);
    }
}
