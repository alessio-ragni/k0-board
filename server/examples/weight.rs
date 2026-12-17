//! What k0 itself weighs on this computer, over the last seven days: the figure of the Usage page,
//! at once. It only reads. `cargo run --release -p k0-server --example weight`

fn main() {
    let home = std::path::PathBuf::from(std::env::var("HOME").expect("a home"));
    // An app of its own on a scratch folder: the database in use is not opened.
    let scratch = std::env::temp_dir().join(format!("k0-weight-{}", std::process::id()));
    let app = k0_server::App::open_with(k0_server::Config::scratch(&scratch), k0_server::services::run::Fake::new()).expect("a scratch app");
    let now = k0_core::js::now();
    let began = std::time::Instant::now();
    let w = k0_server::services::weight::measure(&app, &home.join(".claude/projects"), now);
    let pct = |v: f64| format!("{:.2}%", 100. * v / w.all.max(1.));
    println!("k0 itself  {}", pct(w.always + w.opened + w.rounds));
    println!("  always   {}\n  opened   {}\n  rounds   {}", pct(w.always), pct(w.opened), pct(w.rounds));
    println!("read in {:.1}s", began.elapsed().as_secs_f64());
    let _ = std::fs::remove_dir_all(scratch);
}
