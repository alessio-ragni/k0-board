// A window program: no console behind it on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use k0_desk::desk;
use k0_desk::settings;

fn main() {
    k0_engine::launch::widen_path();
    // `--behind` (`scripts/mac-app.sh --dev`): opened by Claude to try a build, minimized, while
    // somebody is working in another window. A click on its icon brings it up.
    let behind = std::env::args().any(|a| a == desk::BEHIND);
    // `k0-desk <folder> [what to write in the box]`
    let folder = std::env::args_os().nth(1).map(PathBuf::from).filter(|p| p.is_dir());
    // Started by the update it just installed: the tabs that were open come back, once the old
    // one has let go of the port.
    let restoring = std::env::args().any(|a| a == k0_desk::update::RESTORE);
    if restoring {
        let port = k0_desk::serving::port();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while std::net::TcpListener::bind(("127.0.0.1", port)).is_err() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    let draft = std::env::args().skip(2).filter(|a| a != k0_desk::update::RESTORE && a != desk::BEHIND).collect::<Vec<_>>().join(" ");
    k0_engine::launch::keep_search_path_in(k0_desk::memory::folder().join("path"));
    std::thread::spawn(k0_engine::launch::search_path);

    // What goes wrong from here on is written down, for whoever reports a problem.
    k0_core::journal::begin(&k0_server::Config::from_env().k0_home);
    let _ = k0_engine::session::ENDED
        .set(|code| k0_core::journal::note("Claude Code ended by itself", &code.map_or("no code".into(), |c| format!("code {c}"))));

    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    app.on_reopen(desk::open_window);
    app.run(move |cx| {
        gpui_kit::init(cx);
        settings::init(cx);
        desk::init(cx);
        k0_desk::copying::init(cx, k0_desk::copying::to_the_clipboard);
        // k0 Dev takes no orders for the stories' sessions: they belong to k0.
        if !k0_desk::dev() {
            k0_desk::link::start(cx);
        }
        // k0's server, one at a time: ours when the port is free, the old k0's client when not.
        k0_desk::serving::start(k0_desk::serving::config(k0_desk::serving::port()), cx);
        #[cfg(target_os = "macos")]
        {
            if !k0_desk::dev() {
                k0_desk::menubar::start(cx);
            }
        }
        // Asked before the window is drawn: a k0 nobody has used opens on its first page.
        k0_desk::setup::init(cx);
        desk::bind_menu(cx);
        match folder {
            Some(cwd) => desk::open(desk::Wanted { draft, ..desk::Wanted::fresh(cwd) }, cx),
            None => desk::open_window(cx),
        }
        if restoring {
            k0_desk::update::reopen_tabs(cx);
        }
        // The tabs with a star come back however k0 was closed; after an update they are open already.
        desk::reopen_starred(cx);
        // Newer versions, looked for now and every hour.
        k0_desk::update::start(cx);
        if behind {
            desk::minimize(cx);
        } else {
            cx.activate(true);
        }
    });
}
