//! The setup page allows only its own script, which the browser knows by this hash.
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

fn main() {
    println!("cargo:rerun-if-changed=src/setup.html");
    let page = std::fs::read_to_string("src/setup.html").unwrap();
    let script = page
        .split_once("<script>")
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    println!(
        "cargo:rustc-env=SETUP_SCRIPT_HASH={}",
        STANDARD.encode(Sha256::digest(script))
    );
}
