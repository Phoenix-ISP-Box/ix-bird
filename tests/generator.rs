//! Golden output and every overlap/validation rule, run against the real program.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BGP: &str = "example-bgp.yaml";
const STATIC: &str = "example-static.yaml";

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn example(name: &str) -> PathBuf {
    root().join("examples/customers").join(name)
}

/// A fresh folder for one test.
fn folder(test: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn generate(customers: &[PathBuf], out: &Path) -> (bool, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_ix-bird-gen"))
        .arg("--services")
        .arg(root().join("examples/services.yaml"))
        .arg("--out")
        .arg(out)
        .args(customers)
        .output()
        .unwrap();
    (o.status.success(), String::from_utf8(o.stderr).unwrap())
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<_> =
        fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

#[test]
fn examples_match_golden() {
    let (out, golden) = (folder("golden"), root().join("tests/golden"));
    let (ok, err) = generate(&[example(BGP), example(STATIC)], &out);
    assert!(ok, "{err}");
    assert_eq!(names(&out), names(&golden));
    for n in names(&golden) {
        assert_eq!(fs::read_to_string(out.join(&n)).unwrap(), fs::read_to_string(golden.join(&n)).unwrap(), "{n}");
    }
}

#[test]
fn bgp_lane_has_no_static_routes_and_rejects_the_default_first() {
    let out = folder("bgp_lane");
    generate(&[example(BGP)], &out);
    assert!(!fs::read_to_string(out.join("examplebgpnetworks.sh")).unwrap().contains("ip route add"));
    let bird = fs::read_to_string(out.join("examplebgpnetworks.bird")).unwrap();
    let filter = bird.split("filter in_cache_examplebgpnetworks {\n").nth(1).unwrap();
    assert!(filter.trim_start().starts_with("if net = 0.0.0.0/0 then reject;"));
}

#[test]
fn a_customer_moved_to_static_loses_its_bird_file() {
    let out = folder("moved");
    generate(&[example(BGP)], &out);
    assert!(out.join("examplebgpnetworks.bird").exists());
    let file = out.join("c.yaml");
    fs::write(&file, fs::read_to_string(example(BGP)).unwrap().replace("routing: bgp", "routing: static")).unwrap();
    assert!(generate(&[file], &out).0);
    assert!(!out.join("examplebgpnetworks.bird").exists());
}

/// Both examples with one text changed in one of them: the program must refuse, and say why.
fn refused(test: &str, changed: &str, from: &str, to: &str, expect: &str) {
    let dir = folder(test);
    let files: Vec<PathBuf> = [BGP, STATIC]
        .iter()
        .map(|n| {
            let mut text = fs::read_to_string(example(n)).unwrap();
            if *n == changed {
                assert!(text.contains(from), "{from} is not in {n}");
                text = text.replacen(from, to, 1);
            }
            let p = dir.join(n);
            fs::write(&p, text).unwrap();
            p
        })
        .collect();
    let (ok, err) = generate(&files, &dir.join("out"));
    assert!(!ok);
    assert!(err.contains(expect), "{err}");
    assert!(!dir.join("out").exists(), "nothing may be written when a check fails");
}

#[test]
fn same_prefix_two_customers_same_service() {
    refused("same_prefix", STATIC, "192.0.2.128/29", "203.0.113.0/26", "overlaps Example Bgp Networks's");
}
#[test]
fn duplicate_table() {
    refused("dup_table", STATIC, "table: 202", "table: 201", "table 201 used by");
}
#[test]
fn duplicate_vlan() {
    refused("dup_vlan", STATIC, "vlan: 3002", "vlan: 3001", "vlan bond0.3001 used by");
}
#[test]
fn overlapping_link() {
    let to = "local: 10.30.1.5/29\n    peer: 10.30.1.6";
    refused("link", STATIC, "local: 10.30.2.1/30\n    peer: 10.30.2.2", to, "link 10.30.1.0/29 overlaps");
}
#[test]
fn denied_prefix() {
    refused("denied", STATIC, "192.0.2.128/29", "198.51.100.200/29", "overlaps denied");
}
#[test]
fn reserved_table() {
    refused("reserved", STATIC, "table: 202", "table: 999", "reserved");
}
#[test]
fn peer_outside_link() {
    refused("peer", STATIC, "peer: 10.30.2.2", "peer: 10.99.0.2", "must be another address inside");
}
#[test]
fn bgp_needs_peer_as() {
    refused("peer_as", BGP, "peer_as: 64510", "", "bgp.peer_as missing");
}
#[test]
fn bgp_prefix_longer_than_24() {
    refused("longer", BGP, "203.0.113.0/24", "203.0.113.0/25", "longer than /24");
}
#[test]
fn unknown_service() {
    refused("service", STATIC, "service: CACHE", "service: NOPE", "unknown service");
}
