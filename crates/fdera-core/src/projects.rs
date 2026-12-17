use crate::{capture, discovery::worktrees, repo_root};
use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
pub struct Project {
    pub path: String,
    pub trees: Vec<Value>,
}

#[derive(Default, Serialize)]
pub struct Inventory {
    pub projects: Vec<Project>,
    pub errors: Vec<String>,
}

fn identity(path: &Path) -> Result<(PathBuf, PathBuf)> {
    let root = repo_root(path)?;
    let common = capture(
        "git",
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        Some(&root),
    )?;
    Ok((root, Path::new(common.trim_end()).canonicalize()?))
}

fn inspect(root: &Path, common: &Path) -> Result<Project> {
    let mut trees = worktrees(root)?;
    let path = trees
        .first()
        .and_then(|t| t["worktree"].as_str())
        .context("Git returned no worktrees")?
        .to_owned();
    for tree in &mut trees {
        if tree.get("bare").is_some() || tree.get("prunable").is_some() {
            continue;
        }
        let Some(dir) = tree["worktree"].as_str() else {
            continue;
        };
        let dir = Path::new(dir);
        // A deleted checkout may now resolve to an unrelated parent repository.
        if !dir.join(".git").exists() || !matches!(identity(dir), Ok((_, ref git)) if git == common)
        {
            tree["status"] = json!("Unavailable");
            continue;
        }
        match capture(
            "git",
            &[
                "--no-optional-locks",
                "-c",
                "core.fsmonitor=false",
                "status",
                "--porcelain=v2",
                "--branch",
                "--no-renames",
                "-z",
                "--untracked-files=normal",
            ],
            Some(dir),
        ) {
            Ok(output) => {
                let mut changes = 0;
                for entry in output.split('\0').filter(|s| !s.is_empty()) {
                    if let Some(upstream) = entry.strip_prefix("# branch.upstream ") {
                        tree["upstream"] = json!(upstream);
                    } else if let Some(counts) = entry.strip_prefix("# branch.ab ") {
                        if let Some((ahead, behind)) = counts.split_once(' ') {
                            tree["ahead"] = json!(ahead
                                .strip_prefix('+')
                                .and_then(|n| n.parse::<usize>().ok()));
                            tree["behind"] = json!(behind
                                .strip_prefix('-')
                                .and_then(|n| n.parse::<usize>().ok()));
                        }
                    } else if !entry.starts_with("# ") {
                        changes += 1;
                    }
                }
                tree["changes"] = json!(changes);
                tree["status"] = json!(if changes == 0 { "Clean" } else { "Modified" });
            }
            Err(_) => tree["status"] = json!("Unavailable"),
        }
    }
    Ok(Project { path, trees })
}

pub fn inventory(paths: &[String]) -> Inventory {
    let mut seen = HashSet::new();
    let mut result = Inventory::default();
    for path in paths {
        let project = identity(Path::new(path)).and_then(|(root, common)| {
            if seen.contains(&common) {
                return Ok(None);
            }
            let project = inspect(&root, &common)?;
            seen.insert(common);
            Ok(Some(project))
        });
        match project {
            Ok(Some(project)) => result.projects.push(project),
            Ok(None) => (),
            Err(error) => result.errors.push(format!("{path}: {error}")),
        }
    }
    result
}
