use super::{project_response, remote, SessionCredential};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};

pub struct SimulationBranch {
    pub folder: u64,
    pub name: String,
    pub parents: Vec<String>,
    pub creator: Option<String>,
}

#[derive(Deserialize)]
struct Folder {
    id: u64,
    simulation_branch: Option<String>,
    simulation_state: Option<String>,
    #[serde(default)]
    simulation_sources: Vec<String>,
    simulation_creator: Option<Creator>,
}

#[derive(Deserialize)]
struct Creator {
    name: String,
}

#[derive(Deserialize)]
struct Folders {
    items: Vec<Folder>,
    next_cursor: Option<u64>,
}

pub fn simulation_branches(
    session: &SessionCredential,
    slug: &str,
) -> Result<Vec<SimulationBranch>, String> {
    let endpoint = remote::endpoint(session.base().as_str(), slug)?
        .join("folders")
        .map_err(|e| e.to_string())?;
    let mut branches = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut before: Option<u64> = None;
    // The website permits 100 folders and pages them in groups of 25.
    // Leave room for older projects. Do not present a partial graph as complete.
    for _ in 0..40 {
        let mut url = endpoint.clone();
        if let Some(cursor) = before {
            url.query_pairs_mut()
                .append_pair("before", &cursor.to_string());
        }
        let mut response = project_response(session, &url)?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(format!(
                "Could not load simulation branches (HTTP {status})."
            ));
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(1024 * 1024)
            .read_to_vec()
            .map_err(|_| "Could not read simulation folders.")?;
        let page: Folders =
            serde_json::from_slice(&body).map_err(|_| "Unrecognized simulation folder list.")?;
        if page.items.len() > 25
            || page.next_cursor.is_some_and(|n| {
                n == 0 || page.items.is_empty() || before.is_some_and(|old| n >= old)
            })
        {
            return Err("Invalid simulation folder pagination.".into());
        }
        for folder in page.items {
            if folder.id == 0 || !seen.insert(folder.id) {
                return Err("Simulation folders changed during loading. Refresh branches.".into());
            }
            let Some(name) = folder.simulation_branch else {
                continue;
            };
            if !matches!(folder.simulation_state.as_deref(), None | Some("active")) {
                continue;
            }
            let valid = |s: &str| !s.trim().is_empty() && !s.chars().any(char::is_control);
            let creator = folder
                .simulation_creator
                .map(|c| c.name)
                .filter(|s| !s.trim().is_empty());
            if !valid(&name)
                || folder.simulation_sources.iter().any(|s| !valid(s))
                || creator.as_deref().is_some_and(|s| !valid(s))
            {
                return Err("Invalid simulation branch metadata.".into());
            }
            let entry = SimulationBranch {
                folder: folder.id,
                name: name.clone(),
                parents: folder.simulation_sources,
                creator,
            };
            if branches.insert(name, entry).is_some() {
                return Err(
                    "Simulation branch names changed during loading. Refresh branches.".into(),
                );
            }
        }
        match page.next_cursor {
            Some(next) => before = Some(next),
            None => return Ok(branches.into_values().collect()),
        }
    }
    Err("Too many simulation folders to show the complete graph.".into())
}
