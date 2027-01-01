//! ix-bird-gen: one YAML per customer + one services.yaml -> out/<slug>.sh   (VLAN, source rules, routes, HTB shaper)
//!                                                          out/<slug>.bird (BIRD include, only with a BGP lane)
use ix_bird::{load, render, validate};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "\
usage: ix-bird-gen --services services.yaml --out DIR [--check] customer.yaml...

  --services FILE   the services, the deny list and the reserved tables
  --out DIR         where the generated files go (created if missing)
  --check           validate only, write nothing";

#[derive(Default)]
struct Args {
    services: String,
    out: String,
    check: bool,
    customers: Vec<String>,
}

fn parse(argv: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut a = Args::default();
    let mut argv = argv;
    let mut files_only = false;
    while let Some(arg) = argv.next() {
        if files_only || !arg.starts_with('-') {
            a.customers.push(arg);
            continue;
        }
        let (key, inline) = match arg.split_once('=') {
            Some((k, v)) => (k.to_string(), Some(v.to_string())),
            None => (arg, None),
        };
        let mut value = || inline.clone().or_else(|| argv.next()).ok_or(format!("{key} needs a value"));
        match key.as_str() {
            "--services" => a.services = value()?,
            "--out" => a.out = value()?,
            "--check" => a.check = true,
            "--" => files_only = true,
            "-h" | "--help" => return Ok(None),
            _ => return Err(format!("unknown option {key}")),
        }
    }
    for (v, name) in [(&a.services, "--services"), (&a.out, "--out")] {
        if v.is_empty() {
            return Err(format!("{name} is required"));
        }
    }
    if a.customers.is_empty() {
        return Err("no customer file given".into());
    }
    Ok(Some(a))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn run(a: &Args) -> Result<(), String> {
    let services = load::services(&a.services)?;
    let customers = a.customers.iter().map(|p| load::customer(p, &services)).collect::<Result<Vec<_>, _>>()?;
    validate::validate(&customers, &services)?;
    if a.check {
        println!("ix-bird: {} customers OK", customers.len());
        return Ok(());
    }
    let out = Path::new(&a.out);
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", a.out))?;
    write(&out.join("common.conf"), &render::common(&services.deny))?;
    for c in &customers {
        let slug = &c.slug;
        write(&out.join(format!("{slug}.sh")), &render::shell(c, &services))?;
        let path = out.join(format!("{slug}.bird"));
        let text = render::bird(c, &services);
        if !text.is_empty() {
            write(&path, &text)?;
            println!("ix-bird: {slug}.sh + {slug}.bird");
        } else {
            // a customer that moved from BGP to static must not keep its old BIRD file
            if path.exists() {
                std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            }
            println!("ix-bird: {slug}.sh");
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse(std::env::args().skip(1)) {
        Ok(Some(a)) => a,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("ix-bird: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ix-bird: {e}");
            ExitCode::FAILURE
        }
    }
}
