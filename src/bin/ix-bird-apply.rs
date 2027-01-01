//! ix-bird-apply: install or remove one customer on the router.
use ix_bird::router::{birdc, env, output, quiet, run};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
ix-bird-apply - install or remove one customer on the router

  ix-bird-apply install <slug>   run <slug>.sh, then install <slug>.bird (parse-checked) and reload BIRD
  ix-bird-apply remove  <slug>   take the customer out of BIRD, flush its BIRD routes, delete its rules/VLANs
  ix-bird-apply check            parse the current BIRD configuration

Files come from $IXBIRD_SRC (default: current directory): <slug>.sh, <slug>.bird, common.conf.
Environment: BIRD_DIR (/etc/bird), BIRD_CONF ($BIRD_DIR/bird.conf), BIRD_BIN (bird), BIRDC (birdc;
             /etc/bird/birdcl is used when it is there), CFG_DIR (/etc) where <slug>.sh is kept as <slug>.cfg for boot.";

type Res<T> = Result<T, String>;

struct Router {
    bird_dir: PathBuf,
    bird_conf: PathBuf,
    bird_bin: String,
    birdc: String,
    cfg_dir: PathBuf,
    src: PathBuf,
}

fn at<T>(path: &Path, r: std::io::Result<T>) -> Res<T> {
    r.map_err(|e| format!("{}: {e}", path.display()))
}

/// `path` with an ending added: x.conf -> x.conf.bak
fn plus(path: &Path, end: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(end);
    p.into()
}

impl Router {
    fn from_env() -> Router {
        let bird_dir = env("BIRD_DIR", "/etc/bird");
        Router {
            bird_conf: env("BIRD_CONF", &format!("{bird_dir}/bird.conf")).into(),
            bird_dir: bird_dir.into(),
            bird_bin: env("BIRD_BIN", "bird"),
            birdc: birdc(),
            cfg_dir: env("CFG_DIR", "/etc").into(),
            src: env("IXBIRD_SRC", ".").into(),
        }
    }

    fn customers(&self) -> PathBuf {
        self.bird_dir.join("customers")
    }

    fn check(&self) -> bool {
        run(&self.bird_bin, &["-p", "-c", &self.bird_conf.to_string_lossy()])
    }

    fn reload(&self) -> Res<()> {
        let out = output(&self.birdc, &["configure"])?;
        println!("{}", out.trim_end());
        if out.contains("Reconfigured") || out.contains("Reconfiguration in progress") {
            Ok(())
        } else {
            Err("birdc configure failed".into())
        }
    }

    /// The deny list and the two include lines, added to bird.conf once.
    fn install_common(&self) -> Res<()> {
        let dir = self.customers();
        at(&dir, fs::create_dir_all(&dir))?;
        let keep = dir.join("00_placeholder.conf");
        if !keep.is_file() {
            at(&keep, fs::write(&keep, "# keeps the include glob non-empty\n"))?;
        }
        let (common, installed) = (self.src.join("common.conf"), self.bird_dir.join("ixbird-common.conf"));
        if common.is_file() {
            at(&common, fs::copy(&common, &installed))?;
        }
        let mut conf = at(&self.bird_conf, fs::read_to_string(&self.bird_conf))?;
        if !conf.contains("ix-bird includes") {
            conf += &format!(
                "\n# ---- ix-bird includes (customer lanes) ----\ninclude \"{}\";\ninclude \"{}/*.conf\";\n",
                installed.display(),
                dir.display()
            );
            let new = plus(&self.bird_conf, ".new");
            at(&new, fs::write(&new, conf))?;
            at(&self.bird_conf, fs::rename(&new, &self.bird_conf))?;
        }
        Ok(())
    }

    fn install(&self, slug: &str) -> Res<()> {
        let script = self.src.join(format!("{slug}.sh"));
        if !script.is_file() {
            return Err(format!("{} not found", script.display()));
        }
        let cfg = self.cfg_dir.join(format!("{slug}.cfg"));
        at(&cfg, fs::copy(&script, &cfg))?;
        // Its exit status says nothing: on a second run "already exists" is normal.
        run("sh", &[&cfg.to_string_lossy()]);

        let bird = self.src.join(format!("{slug}.bird"));
        let live = self.customers().join(format!("{slug}.conf"));
        if bird.is_file() {
            self.install_common()?;
            let (bak, new, bad) = (plus(&live, ".bak"), plus(&live, ".new"), plus(&live, ".bad"));
            let had_one = live.is_file();
            if had_one {
                at(&bak, fs::copy(&live, &bak))?;
            }
            at(&new, fs::copy(&bird, &new))?;
            at(&live, fs::rename(&new, &live))?;
            if !self.check() {
                at(&bad, fs::rename(&live, &bad))?;
                // Only the version replaced just now; an older .bak may be from a customer removed since.
                if had_one {
                    at(&live, fs::rename(&bak, &live))?;
                }
                return Err(format!(
                    "BIRD rejected {slug}.bird (kept as {}); running configuration unchanged",
                    bad.display()
                ));
            }
            self.reload()?;
        } else {
            self.unbird(slug)?;
        }
        println!("ix-bird-apply: {slug} installed");
        Ok(())
    }

    /// Takes the customer out of BIRD and flushes the routes BIRD leaves behind (`persist on`).
    fn unbird(&self, slug: &str) -> Res<()> {
        let live = self.customers().join(format!("{slug}.conf"));
        if !live.is_file() {
            return Ok(());
        }
        let text = at(&live, fs::read_to_string(&live))?;
        let tables: BTreeSet<&str> =
            text.lines().filter_map(|l| l.trim().strip_prefix("kernel table ")?.strip_suffix(';')).collect();
        at(&live, fs::rename(&live, plus(&live, ".off")))?;
        self.reload()?;
        for t in tables {
            quiet("ip", &["route", "flush", "table", t, "proto", "bird"]);
        }
        Ok(())
    }

    fn remove(&self, slug: &str) -> Res<()> {
        self.unbird(slug)?;
        let cfg = self.cfg_dir.join(format!("{slug}.cfg"));
        if !cfg.is_file() {
            println!("ix-bird-apply: no {}, BIRD part removed", cfg.display());
            return Ok(());
        }
        let text = at(&cfg, fs::read_to_string(&cfg))?;
        let lines: Vec<Vec<&str>> = text.lines().map(|l| l.split_whitespace().collect()).collect();
        let tables: BTreeSet<&str> = lines
            .iter()
            .filter_map(|w| match w[..] {
                ["ip", "rule", "add", "from", _, "table", t] => Some(t),
                _ => None,
            })
            .collect();
        for t in tables {
            while quiet("ip", &["rule", "del", "table", t]) {}
            quiet("ip", &["route", "flush", "table", t]);
        }
        for w in &lines {
            if let ["ip", "link", "add", "link", _, "name", dev, ..] = w[..] {
                quiet("ip", &["link", "del", dev]);
            }
        }
        let off = plus(&cfg, ".off");
        at(&cfg, fs::rename(&cfg, &off))?;
        println!("ix-bird-apply: {slug} removed (cfg kept as {})", off.display());
        Ok(())
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let router = Router::from_env();
    let result = match args[..] {
        ["install" | "remove", slug] if slug.is_empty() || slug.starts_with(['.', '-']) || slug.contains('/') => {
            Err(format!("{slug:?} is not a customer slug"))
        }
        ["install", slug] => router.install(slug),
        ["remove", slug] => router.remove(slug),
        ["install"] => Err("usage: install <slug>".into()),
        ["remove"] => Err("usage: remove <slug>".into()),
        ["check"] if router.check() => {
            println!("ix-bird-apply: BIRD configuration OK");
            Ok(())
        }
        ["check"] => Err("BIRD configuration rejected".into()),
        _ => {
            println!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ix-bird-apply: {e}");
            ExitCode::FAILURE
        }
    }
}
