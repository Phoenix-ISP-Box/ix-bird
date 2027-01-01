//! What the router-side tools share: settings from the environment and running commands.
use std::process::{Command, Stdio};

/// An environment setting, or its default when unset or empty.
pub fn env(name: &str, default: &str) -> String {
    std::env::var(name).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| default.into())
}

/// A command line from a setting: it may carry options, e.g. BIRDC="birdcl -s /var/run/bird.ctl".
pub fn command(line: &str, args: &[&str]) -> Command {
    let mut words = line.split_whitespace();
    let mut c = Command::new(words.next().unwrap_or_default());
    c.args(words).args(args);
    c
}

/// Runs a command and returns its output (stdout, then stderr), or why it could not start.
pub fn output(line: &str, args: &[&str]) -> Result<String, String> {
    let o = command(line, args).stdin(Stdio::null()).output().map_err(|e| format!("{line}: {e}"))?;
    Ok(String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
}

/// Runs a command with its output shown; true when it succeeded.
pub fn run(line: &str, args: &[&str]) -> bool {
    command(line, args).stdin(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Same, with its error messages dropped.
pub fn quiet(line: &str, args: &[&str]) -> bool {
    command(line, args).stdin(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// The BIRD client: $BIRDC, or a BIRD installed whole in /etc/bird (as on small routers), or birdc from the PATH.
pub fn birdc() -> String {
    let local = "/etc/bird/birdcl";
    let default = if std::path::Path::new(local).exists() { format!("{local} -s /var/run/bird.ctl") } else { "birdc".into() };
    env("BIRDC", &default)
}
