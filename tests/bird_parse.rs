//! Parses the generated configuration with a real BIRD 2 (`bird -p`, no daemon started).
//! Run: IXBIRD_TEST_BIRD=/usr/sbin/bird cargo test --test bird_parse -- --ignored
use std::fs;
use std::path::Path;
use std::process::Command;

fn parses(bird: &str, conf: &Path) {
    let o = Command::new(bird).arg("-p").arg("-c").arg(conf).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

#[test]
#[ignore = "needs BIRD 2"]
fn bird_accepts_the_generated_files() {
    let bird = std::env::var("IXBIRD_TEST_BIRD").unwrap_or_else(|_| "bird".into());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bird_parse");
    let _ = fs::remove_dir_all(&dir);
    let (out, customers) = (dir.join("out"), dir.join("customers"));
    fs::create_dir_all(&customers).unwrap();
    let ok = Command::new(env!("CARGO_BIN_EXE_ix-bird-gen"))
        .arg("--services")
        .arg(root.join("examples/services.yaml"))
        .arg("--out")
        .arg(&out)
        .args(["example-bgp.yaml", "example-static.yaml"].map(|f| root.join("examples/customers").join(f)))
        .status()
        .unwrap();
    assert!(ok.success());
    let live = customers.join("examplebgpnetworks.conf");
    fs::copy(out.join("examplebgpnetworks.bird"), &live).unwrap();
    fs::write(customers.join("00_placeholder.conf"), "# keeps the include glob non-empty\n").unwrap();
    let conf = dir.join("bird.conf");
    let (common, all) = (out.join("common.conf"), customers.join("*.conf"));
    let text = format!(
        "router id 192.0.2.254;\nprotocol device {{ }}\ninclude \"{}\";\ninclude \"{}\";\n",
        common.display(),
        all.display()
    );
    fs::write(&conf, text).unwrap();
    parses(&bird, &conf);
    // and with no customers at all (fresh router)
    fs::remove_file(live).unwrap();
    parses(&bird, &conf);
}
