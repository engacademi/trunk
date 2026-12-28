//! The large files of the small Eng Academi, as docs/trunk/LARGE_FILES.md of the website describes them: a bucket that
//! checks what it is sent, and the three requests that sign, record and hand out.
use super::{
    git,
    service::{Reply, Request, State},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    process::Stdio,
};
use trunk_large::{Card, Id, Plan, BOX};

#[derive(Default)]
pub struct Boxes {
    /// Boxes that were announced, with their sizes. They are there once their files are.
    pub announced: BTreeMap<String, u64>,
    /// What `finish` recorded of each file.
    pub files: BTreeMap<String, Value>,
    /// Links from before this number have ended.
    pub links_from: u64,
    /// Each link that is given out ends when this many more requests were made with links.
    pub links_last: Option<u64>,
    asked: u64,
    /// The service is from before large files.
    pub unknown: bool,
}

fn problem(status: u16, code: &str, more: Value) -> Reply {
    let mut detail = json!({ "code": code, "message": "The service said why." });
    detail
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    Reply::json(status, json!({ "detail": detail }))
}

fn list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

/// `POST large/…`, for everybody with a session.
pub fn answer(what: &str, body: &Value, state: &mut State, store: &Path, base: &str) -> Reply {
    let folder = store.join("boxes");
    fs::create_dir_all(&folder).unwrap();
    let boxes = &mut state.large;
    if boxes.unknown {
        return Reply::json(404, json!({ "detail": "Not Found" }));
    }
    let link = |boxes: &Boxes, id: &str| format!("{base}/box/{id}?link={}", boxes.asked);
    match what {
        "start" => {
            let files = body["files"].as_array().unwrap();
            let asked = body["boxes"].as_array().unwrap();
            assert!((1..=2000).contains(&files.len()) && asked.len() <= 1000);
            let have: Vec<&str> = files
                .iter()
                .map(|f| f["sha256"].as_str().unwrap())
                .filter(|id| boxes.files.contains_key(*id))
                .collect();
            if have.len() == files.len() {
                return Reply::json(
                    200,
                    json!({ "have": have, "boxes": [], "expires_in": 3600 }),
                );
            }
            let mut missing = Vec::new();
            for asked in asked {
                let (id, size) = (
                    asked["id"].as_str().unwrap(),
                    asked["size"].as_u64().unwrap(),
                );
                assert!(size > 28 && size <= BOX as u64, "a box of {size} bytes");
                boxes.announced.insert(id.into(), size);
                if !folder.join(id).exists() {
                    let sum = STANDARD.encode(Id::read(id).unwrap().0);
                    missing.push(json!({ "id": id, "url": link(boxes, id), "headers": { "x-amz-checksum-sha256": sum } }));
                }
            }
            Reply::json(
                200,
                json!({ "have": have, "boxes": missing, "expires_in": 3600 }),
            )
        }
        "finish" => {
            let files = body["files"].as_array().unwrap();
            assert!((1..=2000).contains(&files.len()));
            let mut missing = BTreeSet::new();
            for file in files {
                let needed = list(&file["boxes"])
                    .into_iter()
                    .chain([file["plan"]["box"].as_str().unwrap().to_owned()]);
                missing.extend(needed.filter(|id| !folder.join(id).exists()));
            }
            if !missing.is_empty() {
                return problem(422, "missing_boxes", json!({ "missing_boxes": missing }));
            }
            for file in files {
                let stored = part(
                    &folder,
                    file["plan"]["box"].as_str().unwrap(),
                    file["plan"]["offset"].as_u64().unwrap(),
                    file["plan"]["length"].as_u64().unwrap(),
                );
                let plan = Plan::unpack(&stored).expect("a plan that adds up");
                let card = Card {
                    id: Id::read(file["sha256"].as_str().unwrap()).unwrap(),
                    size: file["size"].as_u64().unwrap(),
                };
                assert_eq!(plan.card, card);
                assert_eq!(
                    plan.boxes.iter().map(Id::to_string).collect::<Vec<_>>(),
                    list(&file["boxes"])
                );
                for piece in &plan.pieces {
                    let size = folder
                        .join(plan.boxes[piece.in_box as usize].to_string())
                        .metadata()
                        .unwrap()
                        .len();
                    assert!(u64::from(piece.offset + piece.stored) <= size - 56);
                }
                boxes.files.insert(card.id.to_string(), file.clone());
            }
            Reply::json(
                200,
                json!({ "have": files.iter().map(|f| &f["sha256"]).collect::<Vec<_>>() }),
            )
        }
        "links" => {
            let wanted = list(&body["files"]);
            assert!((1..=1000).contains(&wanted.len()));
            let (mut files, mut links) = (BTreeMap::new(), BTreeMap::new());
            for id in wanted {
                let Some(file) = boxes.files.get(&id) else {
                    continue;
                };
                for id in list(&file["boxes"])
                    .into_iter()
                    .chain([file["plan"]["box"].as_str().unwrap().to_owned()])
                {
                    links.insert(id.clone(), link(boxes, &id));
                }
                files.insert(
                    id,
                    json!({ "size": file["size"], "plan": file["plan"], "boxes": file["boxes"] }),
                );
            }
            Reply::json(
                200,
                json!({ "files": files, "boxes": links, "expires_in": 3600 }),
            )
        }
        _ => problem(404, "not_found", json!({})),
    }
}

fn part(folder: &Path, id: &str, from: u64, length: u64) -> Vec<u8> {
    let mut file = File::open(folder.join(id)).unwrap();
    file.seek(SeekFrom::Start(from)).unwrap();
    let mut bytes = vec![0; length as usize];
    file.read_exact(&mut bytes).unwrap();
    bytes
}

/// What the bucket does with a signed link.
pub fn bucket(
    method: &str,
    id: &str,
    link: u64,
    request: &Request,
    state: &mut State,
    store: &Path,
) -> Reply {
    assert!(
        !request.headers.contains_key("authorization"),
        "the session leaked to the storage service"
    );
    let path = store.join("boxes").join(id);
    let boxes = &mut state.large;
    boxes.asked += 1;
    let ended = boxes
        .links_last
        .is_some_and(|last| boxes.asked > link + last);
    if link < boxes.links_from || ended {
        return Reply(
            403,
            Vec::new(),
            b"<Error><Code>AccessDenied</Code></Error>".to_vec(),
        );
    }
    if method == "PUT" {
        assert_eq!(
            boxes.announced.get(id),
            Some(&(request.body.len() as u64)),
            "another length than the signed one"
        );
        let signed = STANDARD.encode(Id::read(id).unwrap().0);
        assert_eq!(request.headers.get("x-amz-checksum-sha256"), Some(&signed));
        if Id::of(&request.body).to_string() != id {
            return Reply(
                400,
                Vec::new(),
                b"<Error><Code>BadDigest</Code></Error>".to_vec(),
            );
        }
        fs::write(path, &request.body).unwrap();
        return Reply(200, Vec::new(), Vec::new());
    }
    let Ok(meta) = path.metadata() else {
        return Reply(404, Vec::new(), Vec::new());
    };
    let range = request
        .headers
        .get("range")
        .and_then(|r| r.strip_prefix("bytes=")?.split_once('-'));
    let (from, to) = range.expect("a range");
    let (from, to): (u64, u64) = (from.parse().unwrap(), to.parse().unwrap());
    assert!(
        from <= to && to < meta.len(),
        "{from}-{to} of {}",
        meta.len()
    );
    Reply(
        206,
        Vec::new(),
        part(&store.join("boxes"), id, from, to + 1 - from),
    )
}

/// Cards that these commits bring and whose files are not recorded.
pub fn missing(state: &State, store: &Path, tips: &[&str]) -> Vec<Value> {
    let known: Vec<String> = state.refs.values().map(|id| format!("^{id}")).collect();
    let mut args = vec!["rev-list", "--objects"];
    args.extend(tips);
    args.extend(known.iter().map(String::as_str));
    let listed = git(store, &args).stdout;
    let ids: Vec<&[u8]> = listed
        .split(|&b| b == b'\n')
        .filter_map(|line| line.split(|&b| b == b' ').next())
        .collect();
    let mut asking = super::isolated("git")
        .current_dir(store)
        .args([
            "cat-file",
            "--batch-check=%(objecttype) %(objectsize) %(objectname)",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = asking.stdin.take().unwrap();
    let ids = ids.join(&b'\n');
    std::thread::spawn(move || input.write_all(&ids).ok());
    let kinds = String::from_utf8(asking.wait_with_output().unwrap().stdout).unwrap();
    let mut missing = Vec::new();
    for line in kinds.lines() {
        let Some((size, id)) = line
            .strip_prefix("blob ")
            .and_then(|rest| rest.split_once(' '))
        else {
            continue;
        };
        if size.parse::<u64>().unwrap() > 1024 {
            continue;
        }
        if let Some(card) = Card::read(&git(store, &["cat-file", "blob", id]).stdout) {
            if !state.large.files.contains_key(&card.id.to_string()) {
                missing.push(json!({ "sha256": card.id, "size": card.size }));
            }
        }
    }
    missing
}
