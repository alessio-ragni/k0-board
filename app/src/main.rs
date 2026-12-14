// A window program: no console behind it on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use gpui_kit::*;
use k0_desk::desk::{self, OpenSettings, Search, ShowBoard};
use k0_desk::settings;

actions!(k0_desk, [Quit, CheckForUpdates]);

fn main() {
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
    let draft = std::env::args().skip(2).filter(|a| a != k0_desk::update::RESTORE).collect::<Vec<_>>().join(" ");
    k0_engine::launch::keep_search_path_in(k0_desk::memory::folder().join("path"));
    std::thread::spawn(k0_engine::launch::search_path);

    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    app.on_reopen(desk::open_window);
    app.run(move |cx| {
        gpui_kit::init(cx);
        settings::init(cx);
        desk::init(cx);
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
        cx.on_action(|_: &Quit, cx| desk::quit(cx));
        cx.on_action(|_: &CheckForUpdates, cx| k0_desk::update::check_now(cx));
        let quit = if cfg!(target_os = "macos") { "cmd-q" } else { "ctrl-q" };
        cx.bind_keys([KeyBinding::new(quit, Quit, None)]);
        let mut items = vec![
            MenuItem::action("Board", ShowBoard),
            MenuItem::action("Search", Search),
            MenuItem::action("Settings…", OpenSettings),
        ];
        // k0 Dev is updated by hand: it has nothing to look for.
        if !k0_desk::dev() {
            items.push(MenuItem::action("Check for Updates…", CheckForUpdates));
        }
        items.extend([MenuItem::separator(), MenuItem::action("Quit", Quit)]);
        cx.set_menus([Menu { name: "k0".into(), items, disabled: false }]);
        match folder {
            Some(cwd) => desk::open(desk::Wanted { draft, ..desk::Wanted::fresh(cwd) }, cx),
            None => desk::open_window(cx),
        }
        if restoring {
            k0_desk::update::reopen_tabs(cx);
        }
        // Newer versions, looked for now and every hour.
        k0_desk::update::start(cx);
        cx.activate(true);
    });
}
