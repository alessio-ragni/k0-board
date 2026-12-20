//! `k0-server`: the API on its own, without the window. `K0_PORT`, `K0_HOME`, `K0_DB`,
//! `K0_CONFIG` and `K0_CLOUD` mean what they mean to k0's Node server; `K0_RUNNER=sandbox` keeps
//! every process, signal and request inside (the contract harness runs it that way).

fn main() {
    // SIGTERM, SIGINT and SIGHUP are taken by this thread alone, and turned into a clean stop:
    // the power mode released, the writer jobs and sync stopped — what index.js does on them.
    // SAFETY: plain libc signal-mask calls on a set built here, before any other thread exists.
    #[cfg(unix)]
    let set = unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::sigaddset(&mut set, s);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        set
    };
    let cfg = k0_server::Config::from_env();
    let port = cfg.port;
    let handle = match k0_server::start(cfg) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("k0 — could not start: {e}");
            std::process::exit(1);
        }
    };
    eprintln!("k0 — dashboard on http://localhost:{port}");
    #[cfg(unix)]
    {
        let mut sig: libc::c_int = 0;
        // SAFETY: waits on the set blocked above.
        unsafe { libc::sigwait(&set, &mut sig) };
        handle.shutdown();
        std::process::exit(0);
    }
    // Windows has no such signals: Ctrl+C ends the process as it is.
    #[cfg(not(unix))]
    {
        let _running = handle;
        loop {
            std::thread::park();
        }
    }
}
