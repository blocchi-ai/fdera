//! Advisory observations only. A runner in a checkout does not establish ownership.
use crate::{capture, coordination, discovery, projects, recent};
use std::collections::{BTreeMap, BTreeSet};

fn listeners(text: &str) -> BTreeMap<u16, BTreeSet<u32>> {
    let mut ports = BTreeMap::<u16, BTreeSet<u32>>::new();
    for line in text.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if let ["TCP", local, _, "LISTENING", pid] = fields.as_slice() {
            if let (Some(port), Ok(owner)) = (
                local.rsplit(':').next().and_then(|n| n.parse().ok()),
                pid.parse(),
            ) {
                ports.entry(port).or_default().insert(owner);
            }
        }
    }
    ports
}
pub fn report(selected: Option<&str>) -> String {
    let mut lines = vec![
        "Advisory only. Outside applications do not honor Fdera locks automatically.".into(),
        coordination::overview_for(selected).unwrap_or_else(|e| format!("Lock state unknown: {e}")),
    ];
    let inv = selected
        .map(|p| projects::inventory(&[p.to_string()]))
        .unwrap_or_default();
    lines.extend(inv.errors.iter().cloned());
    let mut runners = BTreeMap::<String, Vec<String>>::new();
    let mut ids = BTreeSet::new();
    for p in discovery::processes()
        .into_iter()
        .filter(|p| p.kind == "runner")
    {
        let cwd = p.cwd.as_deref().unwrap_or("");
        if !recent::matches(&inv, selected, cwd) {
            continue;
        }
        ids.insert(p.pid);
        runners
            .entry(if cwd.is_empty() {
                "Unknown directory".into()
            } else {
                cwd.into()
            })
            .or_default()
            .push(format!(
                "{} PID {} · started {} · {:.1}% CPU",
                p.name, p.pid, p.started, p.cpu
            ));
    }
    lines.push(format!(
        "\n{} matching runner processes. Unknown working directories excluded when filtered.",
        ids.len()
    ));
    for (path, group) in runners.iter().take(16) {
        lines.push(format!(
            "{} · {} process(es)\n{}",
            path,
            group.len(),
            group.iter().take(6).cloned().collect::<Vec<_>>().join("\n")
        ));
    }
    #[cfg(windows)]
    match capture("netstat", &["-ano", "-p", "tcp"], None) {
        Ok(raw) => {
            let ports = listeners(&raw);
            lines.push(
                "TCP listeners · multiple PIDs on the same port may use different interfaces"
                    .into(),
            );
            if ports.is_empty() {
                lines.push("No parseable listeners; availability unknown".into());
            }
            for (port, pids) in ports {
                if !ids.is_disjoint(&pids) {
                    lines.push(format!(
                        "Port {port}: PIDs {pids:?}{}",
                        if pids.len() > 1 {
                            " · check possible overlap"
                        } else {
                            ""
                        }
                    ));
                }
            }
        }
        Err(e) => lines.push(format!("TCP listeners unavailable: {e}")),
    }
    lines.push("\nDocker · machine-wide published ports only, project ownership unknown".into());
    match discovery::containers() {
        Ok(v) => {
            let mut bindings = BTreeMap::<String, BTreeSet<String>>::new();
            for container in &v {
                let name = container["Names"].as_str().unwrap_or("unknown");
                let ports = container["Ports"].as_str().unwrap_or("");
                for part in ports.split(',') {
                    if let Some((binding, _)) = part.split_once("->") {
                        bindings
                            .entry(binding.trim().into())
                            .or_default()
                            .insert(name.into());
                    }
                }
            }
            lines.push(format!("{} running containers", v.len()));
            for (b, n) in bindings.iter().take(60) {
                lines.push(format!(
                    "{} · {}{}",
                    b,
                    n.iter().cloned().collect::<Vec<_>>().join(", "),
                    if n.len() > 1 {
                        " · overlapping binding"
                    } else {
                        ""
                    }
                ));
            }
        }
        Err(e) => lines.push(format!("Container ownership unknown: {e}")),
    }
    lines.join("\n")
}
#[test]
fn duplicate_listeners() {
    let p=listeners(" TCP 0.0.0.0:3000 0.0.0.0:0 LISTENING 23\n TCP [::]:3000 [::]:0 LISTENING 23\n TCP 127.0.0.1:3000 0.0.0.0:0 LISTENING 75\n TCP 127.0.0.1:9999 0.0.0.0:0 ESTABLISHED 1");
    assert_eq!(p.len(), 1);
    assert_eq!(p[&3000].len(), 2);
}
