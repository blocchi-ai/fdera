mod mcp;
use anyhow::{bail, Context, Result};
use fdera_core::{discovery, queue};
use std::path::Path;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("status") => {
            let repo = args.next();
            println!("{}", serde_json::to_string_pretty(&discovery::snapshot(repo.as_deref().map(Path::new)))?);
        }
        Some("mcp") => { let repo = args.next().context("Usage: fdera mcp <repo-path>")?; mcp::serve(Path::new(&repo))?; }
        Some("requests") => println!("{}", serde_json::to_string_pretty(&queue::list()?)?),
        Some("run-request") => queue::run_approved(args.next().context("Missing request ID")?.parse()?)?,
        Some("help") | Some("--help") | None => println!("Fdera\n  status [repo-path]\n  mcp <repo-path>\n  requests\n  run-request <approved-id>"),
        _ => bail!("Unknown command; run fdera --help"),
    }
    Ok(())
}
