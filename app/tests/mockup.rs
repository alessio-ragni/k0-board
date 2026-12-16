//! The mockup in `docs/mockup` is kept as k0 is: a change a person would see in one and not in the
//! other stops here. `scripts/mockup/check.mjs` does the comparing, and says what to do.

use std::process::Command;

#[test]
fn the_mockup_is_still_k0() {
    let check = concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/mockup/check.mjs");
    let done = match Command::new("node").arg(check).output() {
        Ok(done) => done,
        // A computer with no Node can still test k0; the ones that make a release have it.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return println!("no node here: the mockup was not compared"),
        Err(e) => panic!("node did not start: {e}"),
    };
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}
