pub mod policy;
pub mod release;
pub mod coordination;
pub mod workboard;
pub mod projects;
pub mod handoffs;
pub mod discovery;
pub mod queue;

use anyhow::{anyhow, bail, Context, Result};
use std::{io::Read, path::{Path, PathBuf}, process::{Command, Stdio}, thread, time::Duration};
use wait_timeout::ChildExt;

/// Run only a fixed executable with separate arguments; never interpolate a shell command.
pub fn command(name: &str) -> Command {
    let executable = if cfg!(windows) { format!("{name}.exe") } else { name.into() };
    let mut cmd = Command::new(executable);
    cmd.env("GH_PROMPT_DISABLED", "1").env("GIT_TERMINAL_PROMPT", "0");
    cmd
}

pub fn capture(name: &str, args: &[&str], cwd: Option<&Path>) -> Result<String> {
    let mut cmd = command(name);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(path) = cwd { cmd.current_dir(path); }
    let mut child = cmd.spawn().with_context(|| format!("Cannot start {name}"))?;
    let mut stdout = child.stdout.take().context("missing stdout")?;
    let mut stderr = child.stderr.take().context("missing stderr")?;
    let out = thread::spawn(move || { let mut bytes = Vec::new(); stdout.read_to_end(&mut bytes).map(|_| bytes) });
    let err = thread::spawn(move || { let mut bytes = Vec::new(); stderr.read_to_end(&mut bytes).map(|_| bytes) });
    let status = match child.wait_timeout(Duration::from_secs(15))? {
        Some(status) => status,
        None => { let _ = child.kill(); let _ = child.wait(); bail!("{name} timed out"); }
    };
    let bytes = out.join().map_err(|_| anyhow!("stdout reader failed"))??;
    let _ = err.join().map_err(|_| anyhow!("stderr reader failed"))??;
    // Do not expose arbitrary stderr (which can contain credentials or private URLs).
    if !status.success() { bail!("{name} exited with {status}"); }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn repo_root(path: &Path) -> Result<PathBuf> {
    let path = path.canonicalize().context("Project directory does not exist")?;
    let result = capture("git", &["rev-parse", "--show-toplevel"], Some(&path))?;
    Ok(PathBuf::from(result.trim()).canonicalize()?)
}
pub mod recent;
pub mod domain;
pub mod checks;
pub mod resources;
