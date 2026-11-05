//! MoneyKeep capture server (mobile-capture.md).
//!
//! A small HTTP/1.1 server on the loopback address that `cloudflared` publishes
//! through a Cloudflare Tunnel. It keeps an encrypted **inbox** of what phones send
//! (expense fields and receipt pictures) and the **lists** document the desktop
//! publishes; it never opens a book. Every request must pass the Cloudflare Access
//! token check and carry a bearer token (RFC 6750): a phone's device token or the
//! desktop token. Logs record method, path template, status and timing only.

pub mod config;
pub mod jwt;
pub mod limits;
pub mod phone_app;
pub mod services;
pub mod store;
pub mod testing;

mod api;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

pub use config::Config;
pub use jwt::{CertsSource, HttpCerts, Identity, Verifier};
pub use phone_app::PhoneApp;

/// This program's version with its build's commit (reported by `/api/v1/health`,
/// mobile-capture.md revision 4).
pub const VERSION: &str = mk_capture_api::BUILD_VERSION;
pub use store::{KeyHome, Store};

/// Where log lines go (standard error by default).
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

/// Log lines to standard error.
pub fn stderr_log() -> Log {
    Arc::new(|line: &str| eprintln!("{line}"))
}

/// Log lines appended to a file (the Windows service has no console). Lines hold no
/// tokens, bodies, amounts or merchants.
pub fn file_log(path: &Path) -> Log {
    let path = path.to_path_buf();
    let lock = Arc::new(Mutex::new(()));
    Arc::new(move |line: &str| {
        use std::io::Write;
        let _guard = lock.lock();
        let secs = Clock::default().now();
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let _ = writeln!(f, "{secs} {line}");
        }
    })
}

/// The server's clock (Unix seconds), adjustable in tests.
#[derive(Debug, Default)]
pub struct Clock {
    offset: AtomicI64,
}

impl Clock {
    pub fn now(&self) -> i64 {
        let real = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
        real.saturating_add(self.offset.load(Ordering::SeqCst))
    }

    /// Move the clock forward (tests).
    pub fn advance(&self, secs: i64) {
        self.offset.fetch_add(secs, Ordering::SeqCst);
    }
}

/// How to run a server.
pub struct Options {
    pub data_dir: PathBuf,
    pub config: Config,
    /// `--allow-lan`: permit a non-loopback listen address.
    pub allow_lan: bool,
    pub key_home: KeyHome,
    /// Where Access certificates come from; `None` uses the team domain over HTTPS.
    pub certs: Option<Arc<dyn CertsSource>>,
    pub log: Log,
    pub clock: Arc<Clock>,
    /// Worker threads.
    pub threads: usize,
    /// The phone app served at `/`; `None` serves the "not built in" page.
    pub phone_app: Option<PhoneApp>,
}

impl std::fmt::Debug for Options {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Options")
            .field("data_dir", &self.data_dir)
            .field("config", &self.config)
            .field("allow_lan", &self.allow_lan)
            .finish_non_exhaustive()
    }
}

impl Options {
    /// Options for `dir` with its `server.toml`.
    pub fn for_dir(dir: &Path, allow_lan: bool) -> Result<Self, String> {
        let text = std::fs::read_to_string(dir.join(config::CONFIG_FILE)).map_err(|e| {
            format!(
                "cannot read {}: {e} (run `moneykeep-server init --data DIR` first)",
                dir.join(config::CONFIG_FILE).display()
            )
        })?;
        Ok(Self {
            data_dir: dir.to_path_buf(),
            config: Config::parse(&text)?,
            allow_lan,
            key_home: KeyHome::Auto,
            certs: None,
            log: stderr_log(),
            clock: Arc::new(Clock::default()),
            threads: 4,
            phone_app: PhoneApp::embedded(),
        })
    }
}

pub(crate) struct State {
    pub store: Mutex<Store>,
    pub limits: Mutex<limits::Limits>,
    pub verifier: Option<Verifier>,
    pub config: Config,
    pub log: Log,
    pub clock: Arc<Clock>,
    pub last_purge: AtomicI64,
    pub phone_app: Option<PhoneApp>,
    /// The latest Access refusal, until a token passes again (revision 8).
    pub access_problem: Mutex<Option<mk_capture_api::AccessProblem>>,
}

/// A running server; stops when dropped.
pub struct Running {
    addr: SocketAddr,
    server: Arc<tiny_http::Server>,
    stopping: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl std::fmt::Debug for Running {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Running").field("addr", &self.addr).finish()
    }
}

impl Running {
    /// The address actually listened on.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Wait until the server stops (the `run` command).
    pub fn wait(mut self) {
        for t in std::mem::take(&mut self.threads) {
            let _ = t.join();
        }
    }

    pub fn stop(self) {
        drop(self);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        for _ in 0..self.threads.len() {
            self.server.unblock();
        }
        for t in std::mem::take(&mut self.threads) {
            let _ = t.join();
        }
    }
}

/// Check the settings, open the inbox and start listening.
pub fn start(opts: Options) -> Result<Running, String> {
    let addr = opts.config.check(opts.allow_lan)?;
    if !addr.ip().is_loopback() {
        (opts.log)(&format!(
            "warning: listening on {addr}, which other computers on the network can reach; \
             Access tokens and bearer tokens are still required"
        ));
    }
    if !opts.config.access_required {
        (opts.log)(
            "warning: access_required = false - Cloudflare Access tokens are not checked (local testing only)",
        );
    }
    let store = Store::open(&opts.data_dir, opts.key_home)?;
    let verifier = if opts.config.access_required {
        let team = opts.config.team_domain();
        let source: Arc<dyn CertsSource> = match opts.certs {
            Some(s) => s,
            None => Arc::new(HttpCerts::for_team(&team)),
        };
        Some(Verifier::new(&team, &opts.config.access_aud, source))
    } else {
        None
    };
    let server = Arc::new(
        tiny_http::Server::http(addr).map_err(|e| format!("cannot listen on {addr}: {e}"))?,
    );
    let actual = server
        .server_addr()
        .to_ip()
        .ok_or_else(|| "the server has no IP address".to_owned())?;
    let state = Arc::new(State {
        store: Mutex::new(store),
        limits: Mutex::new(limits::Limits::default()),
        verifier,
        config: opts.config,
        log: opts.log,
        clock: opts.clock,
        last_purge: AtomicI64::new(0),
        phone_app: opts.phone_app,
        access_problem: Mutex::new(None),
    });
    let stopping = Arc::new(AtomicBool::new(false));
    let mut threads = Vec::new();
    for i in 0..opts.threads.max(1) {
        let server = server.clone();
        let state = state.clone();
        let stopping = stopping.clone();
        let t = std::thread::Builder::new()
            .name(format!("capture-{i}"))
            .spawn(move || {
                while !stopping.load(Ordering::SeqCst) {
                    match server.recv_timeout(Duration::from_millis(500)) {
                        Ok(Some(req)) => api::handle(&state, req),
                        Ok(None) => {}
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| format!("cannot start a worker thread: {e}"))?;
        threads.push(t);
    }
    (state.log)(&format!("listening on http://{actual}"));
    Ok(Running {
        addr: actual,
        server,
        stopping,
        threads,
    })
}

/// `init`: create the data folder, `server.toml`, the inbox and a desktop token.
/// Returns the desktop token (shown once).
pub fn init(dir: &Path, key_home: KeyHome, now: i64) -> Result<zeroize::Zeroizing<String>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    let cfg = dir.join(config::CONFIG_FILE);
    if !cfg.exists() {
        store::write_private(&cfg, config::template().as_bytes())?;
    }
    let s = Store::open(dir, key_home)?;
    if s.has_desktop_token()? {
        return Err(
            "this data folder already has a desktop token; use `rotate-desktop-token` for a new one"
                .into(),
        );
    }
    let token = store::new_token()?;
    s.set_desktop_token(&store::token_hash(&token), now)?;
    Ok(token)
}

/// `rotate-desktop-token`: a new desktop token (the old one stops working).
pub fn rotate_desktop_token(
    dir: &Path,
    key_home: KeyHome,
    now: i64,
) -> Result<zeroize::Zeroizing<String>, String> {
    let s = Store::open(dir, key_home)?;
    let token = store::new_token()?;
    s.set_desktop_token(&store::token_hash(&token), now)?;
    Ok(token)
}

/// `status`: a summary in words.
pub fn status(dir: &Path, key_home: KeyHome) -> Result<String, String> {
    let opts = Options::for_dir(dir, true)?;
    let s = Store::open(dir, key_home)?;
    let (phones, waiting, bytes) = s.counts()?;
    Ok(format!(
        "data folder: {}\nlisten: {}\naccess checks: {}\npaired phones: {phones}\n\
         waiting submissions: {waiting}\ninbox: {} of {} MB\ninbox key: {}",
        dir.display(),
        opts.config.listen,
        if opts.config.access_required {
            "on"
        } else {
            "off (local testing)"
        },
        bytes / (1024 * 1024),
        opts.config.inbox_limit_mb,
        store::key_location(dir),
    ))
}
