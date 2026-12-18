mod mcp;
use anyhow::{bail, Context, Result};
use fdera_core::{discovery, queue};
use std::path::Path;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("validation-status")=>println!("{}",fdera_core::checks::reconcile(args.next().context("id")?.parse()?)?),
        Some("validation-request")=>{
            let path=args.next().context("repository")?;
            println!("{}",fdera_core::checks::prepare(Path::new(&path),args.next().map(|v|v.parse()).transpose()?)?);
        }
        Some("validation-dispatch")=>println!("{}",fdera_core::checks::dispatch(args.next().context("id")?.parse()?,&args.next().context("confirmed sha")?)?),
        Some("clarify")=>fdera_core::coordination::clarify(args.next().context("id")?.parse()?)?,
        Some("audit")=>println!("{}",queue::audit(args.next().context("id")?.parse()?)?),
        Some("defer")=>queue::defer(args.next().context("id")?.parse()?)?,
        Some("decide-info")=>{
            let approve=match args.next().as_deref(){Some("approve")=>true,Some("reject")=>false,_=>bail!("Expected approve or reject")};
            let ids=args.map(|s|s.parse::<i64>()).collect::<std::result::Result<Vec<_>,_>>()?;
            queue::decide_batch(&ids,approve)?;
        }
        Some("group-repo")=>fdera_core::domain::group(Path::new(&args.next().context("repository")?),&args.next().context("group")?)?,
        Some("new-item")=>{
            let v=args.collect::<Vec<_>>();if v.len()!=6{bail!("new-item REPO KEY KIND STREAM TITLE OBJECTIVE")}
            println!("{}",fdera_core::domain::create(Path::new(&v[0]),&v[1],&v[2],&v[3],&v[4],&v[5])?);
        }
        Some("item-link")=>fdera_core::domain::link(args.next().context("item")?.parse()?,&args.next().context("relation")?,&args.next().unwrap_or_default())?,
        Some("resources")=>println!("{}",fdera_core::resources::report(args.next().as_deref())),
        Some("recent")=>{let (rows,errors)=fdera_core::recent::scan();println!("{}",serde_json::to_string_pretty(&(rows,errors))?);}
        Some("projects") => {
            let paths = args.collect::<Vec<_>>();
            if paths.is_empty() { bail!("Usage: fdera projects <repo> [repo ...]"); }
            println!("{}", serde_json::to_string_pretty(&fdera_core::projects::inventory(&paths))?);
        }
        Some("workboard") => {
            let paths = args.collect::<Vec<_>>();
            if paths.is_empty() { bail!("Usage: fdera workboard <repo> [repo ...]"); }
            let inventory = fdera_core::projects::inventory(&paths);
            let mut board = fdera_core::workboard::scan(&inventory);
            board.errors.extend(inventory.errors);
            println!("{}", serde_json::to_string_pretty(&board)?);
        }
        Some("status") => {
            let repo = args.next();
            println!("{}", serde_json::to_string_pretty(&discovery::snapshot(repo.as_deref().map(Path::new)))?);
        }
        Some("mcp") => { let repo = args.next().context("Usage: fdera mcp <repo-path>")?; mcp::serve(Path::new(&repo), None)?; }
        Some("policy-import") => {
            let repo=args.next().context("Missing repository")?;
            let file=args.next().context("Missing reviewed policy JSON file")?;
            println!("Policy revision {}",fdera_core::policy::import(Path::new(&repo),Path::new(&file))?);
        }
        Some("policy-show") => {
            let repo=args.next().context("Missing repository")?;
            println!("{}",serde_json::to_string_pretty(&fdera_core::policy::show(Path::new(&repo))?)?);
        }
        Some("deploy-preflight") => {
            let repo=args.next().context("Missing repository")?;
            let env=args.next().context("Missing environment")?;
            println!("{}",serde_json::to_string_pretty(&fdera_core::policy::preflight(Path::new(&repo),&env)?)?);
        }
        Some("deploy-request") => {
            let repo=args.next().context("Missing repository")?;
            let env=args.next().context("Missing environment")?;
            println!("Request #{} queued; approve in Inbox",fdera_core::policy::prepare(Path::new(&repo),&env)?);
        }
        Some("deploy-dispatch") => {
            let id=args.next().context("Missing request ID")?.parse()?;
            let sha=args.next().context("Missing exact SHA")?;
            if args.next().as_deref()!=Some("--migration-reviewed") || args.next().is_some(){bail!("Explicit migration/dependency review flag required");}
            println!("{}",serde_json::to_string_pretty(&fdera_core::policy::dispatch(id,&sha,true)?)?);
        }
        Some("deploy-reconcile") => {
            let id=args.next().context("Missing request ID")?.parse()?;
            println!("{}",serde_json::to_string_pretty(&fdera_core::policy::reconcile(id)?)?);
        }
        Some("release-status") => {
            let repo=args.next().context("Missing repository")?;
            println!("{}",serde_json::to_string_pretty(&fdera_core::release::inspect(Path::new(&repo))?)?);
        }
        Some("cleanup-preview") => {
            let paths=args.collect::<Vec<_>>();
            if paths.is_empty(){bail!("Usage: fdera cleanup-preview <repo> [repo ...]");}
            println!("{}",serde_json::to_string_pretty(&fdera_core::release::cleanup(&paths))?);
        }
        Some("send-instruction") => {
            let item=args.next().context("Missing work item ID")?.parse()?;
            let session=args.next().context("Missing session ID")?.parse()?;
            let instruction=args.next().context("Missing instruction")?;
            println!("{}",fdera_core::coordination::send_instruction(item,session,&instruction)?);
        }
        Some("cancel-instruction") => {
            let id=args.next().context("Missing command ID")?.parse()?;
            fdera_core::coordination::cancel_instruction(id)?;
        }
        Some("session") => {
            let provider=args.next().context("Missing provider")?;
            let repo=args.next().context("Missing repository")?;
            let key=args.next().context("Missing unique session key")?;
            mcp::serve_session(Path::new(&repo),&provider,&key)?;
        }
        Some("answer-stdin") => {
            use std::io::Read;
            let id=args.next().context("Missing request ID")?.parse()?;
            let mut answer=String::new();
            std::io::stdin().take(32001).read_to_string(&mut answer)?;
            fdera_core::coordination::answer(id,&answer)?;
        }
        Some("answer") => {
            let id=args.next().context("Missing request ID")?.parse()?;
            let answer=args.next().context("Missing answer")?;
            fdera_core::coordination::answer(id,&answer)?;
        }
        Some("handoffs") => {
            let actor = args.next().context("Missing provider")?;
            let repo = args.next().context("Missing repository")?;
            mcp::serve(Path::new(&repo), Some(&actor))?;
        }
        Some("requests") => println!("{}", serde_json::to_string_pretty(&queue::list()?)?),
        Some("run-request") => queue::run_approved(args.next().context("Missing request ID")?.parse()?)?,
        Some("help") | Some("--help") | None => println!("Fdera\n  validation-status ID\n  validation-request REPO [FAILED_RUN_ID]\n  validation-dispatch ID EXACT_SHA\n  clarify ID\n  audit ID\n  defer ID\n  decide-info approve|reject ID...\n  resources [REPO]\n  recent\n  group-repo REPO NAME\n  new-item REPO KEY KIND STREAM TITLE OBJECTIVE\n  item-link ID parent|depends|unlink-parent|unlink-depends|include|exclude|reset|done|reopen [VALUE]\n  projects <repo> [repo ...]\n  workboard <repo> [repo ...]\n  status [repo-path]\n  mcp <repo-path>\n  handoffs <provider> <repo-path>\n  policy-import <repo> <file>\n  policy-show <repo>\n  deploy-preflight <repo> <environment>\n  deploy-request <repo> <environment>\n  deploy-dispatch <id> <exact-sha> --migration-reviewed\n  deploy-reconcile <id>\n  release-status <repo>\n  cleanup-preview <repo> [repo ...]\n  send-instruction <item-id> <session-id> <instruction>\n  cancel-instruction <command-id>\n  session <provider> <repo-path> <session-key>\n  answer <question-id> <answer>\n  requests\n  run-request <approved-id>"),
        _ => bail!("Unknown command; run fdera --help"),
    }
    Ok(())
}
