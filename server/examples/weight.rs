//! What k0 itself weighs on this computer, day by day and over the last seven: the figures of the
//! Usage page, at once. It only reads. `cargo run --release -p k0-server --example weight`

use k0_server::services::weight;

fn main() {
    let home = std::path::PathBuf::from(std::env::var("HOME").expect("a home"));
    let k0_home = std::env::var("K0_HOME").map_or_else(|_| home.join(".k0"), Into::into);
    // An app of its own on a scratch folder: the database in use is not opened.
    let scratch = std::env::temp_dir().join(format!("k0-weight-{}", std::process::id()));
    let app = k0_server::App::open_with(k0_server::Config::scratch(&scratch), k0_server::services::run::Fake::new()).expect("a scratch app");
    let now = k0_core::js::now();
    let began = std::time::Instant::now();
    let days = weight::measure(&app, &home.join(".claude/projects"), &weight::ledger(&k0_home), now - 7 * 86_400_000);
    let pct = |v: f64| format!("{:5.2}%", 100. * v);
    for d in &days {
        println!("{}  {}", k0_core::js::iso(d.at + 43_200_000).get(..10).unwrap_or_default(), pct(d.weight.share(d.weight.k0())));
    }
    let w = weight::week(&days, now);
    println!("\nk0 itself   {}   (wanted: {})", pct(w.share(w.k0())), pct(weight::TARGET));
    for (part, name) in weight::PARTS {
        println!("  {name:<9} {}{}", pct(w.share(w.of(part))), if part.measured() { "" } else { "   worked out" });
    }
    println!("read in {:.1}s", began.elapsed().as_secs_f64());
    let _ = std::fs::remove_dir_all(scratch);
}
