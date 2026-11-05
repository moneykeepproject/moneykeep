//! `moneykeep-server`: the phone capture server's command line
//! (mobile-capture.md "Commands" and revision 2 section B5).

#![allow(clippy::print_stdout)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use moneykeep_server::{Clock, Config, KeyHome, Options, services};

#[derive(Debug, Parser)]
#[command(
    name = "moneykeep-server",
    version,
    about = "MoneyKeep phone capture server (an inbox for your phone's expenses)"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Create the data folder, server.toml, the inbox and the desktop token.
    Init {
        #[arg(long)]
        data: PathBuf,
        /// Keep the inbox key in inbox.key in the data folder (services).
        #[arg(long)]
        key_file: bool,
        /// Print the desktop token as JSON (for MoneyKeep's setup).
        #[arg(long)]
        json: bool,
    },
    /// Write server.toml's Access and address settings (MoneyKeep's setup).
    Configure {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        team_domain: String,
        #[arg(long)]
        aud: String,
        #[arg(long, default_value = mk_capture_api::DEFAULT_LISTEN)]
        listen: String,
        #[arg(long)]
        client_url: Option<String>,
        #[arg(long, default_value = "")]
        service_client_id: String,
    },
    /// Set server.toml's access_aud (MoneyKeep's Check, mobile-capture.md revision
    /// 8); prints {"changed": bool}. The server reads it when it next starts.
    SetAud {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        aud: String,
    },
    /// Run the server in the foreground (for systemd, launchd or by hand).
    Run {
        #[arg(long)]
        data: PathBuf,
        /// Allow listening on a non-loopback address.
        #[arg(long)]
        allow_lan: bool,
        /// Override `listen` from server.toml.
        #[arg(long)]
        listen: Option<String>,
        #[arg(long)]
        key_file: bool,
    },
    /// Run as a Windows service (started by the Service Control Manager).
    ServiceRun {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        allow_lan: bool,
        #[arg(long)]
        key_file: bool,
    },
    /// Replace the desktop token (the old one stops working).
    RotateDesktopToken {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        key_file: bool,
        #[arg(long)]
        json: bool,
    },
    /// Show the data folder's state.
    Status {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        key_file: bool,
    },
    /// The background services (MoneyKeep's guided setup).
    Services {
        #[command(subcommand)]
        action: ServicesCmd,
    },
}

#[derive(Debug, Subcommand)]
enum ServicesCmd {
    /// Print the services' state as JSON.
    Status,
    /// Carry out a plan file written by MoneyKeep (deleted once read), writing a
    /// report file. Needs administrator rights on Windows.
    Apply {
        #[arg(long)]
        plan: PathBuf,
        #[arg(long)]
        report: PathBuf,
    },
}

fn key_home(key_file: bool) -> KeyHome {
    if key_file {
        KeyHome::File
    } else {
        KeyHome::Auto
    }
}

fn print_token(token: &str, json: bool, heading: &str) {
    if json {
        println!("{}", serde_json::json!({ "desktop_token": token }));
    } else {
        println!("{heading}");
        println!("{token}");
    }
}

fn configure(
    data: &Path,
    team_domain: String,
    aud: String,
    listen: String,
    client_url: Option<String>,
    service_client_id: String,
) -> Result<(), String> {
    let path = data.join(moneykeep_server::config::CONFIG_FILE);
    let mut config = match std::fs::read_to_string(&path) {
        Ok(text) => Config::parse(&text)?,
        Err(_) => Config::default(),
    };
    config.access_required = true;
    config.access_team_domain = team_domain;
    config.access_aud = aud;
    config.listen = listen;
    config.client_url = client_url;
    config.access_service_client_id = service_client_id;
    let allow_lan = config
        .listen
        .parse::<std::net::SocketAddr>()
        .is_ok_and(|a| !a.ip().is_loopback());
    config.check(allow_lan)?;
    moneykeep_server::store::write_private(
        &path,
        moneykeep_server::config::render(&config).as_bytes(),
    )
}

fn set_aud(data: &Path, aud: &str) -> Result<(), String> {
    let path = data.join(moneykeep_server::config::CONFIG_FILE);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let changed = match moneykeep_server::config::with_aud(&text, aud)? {
        Some(new) => {
            moneykeep_server::store::write_private(&path, new.as_bytes())?;
            true
        }
        None => false,
    };
    println!("{}", serde_json::json!({ "changed": changed }));
    Ok(())
}

fn apply_plan(plan_file: &Path, report_file: &Path) -> Result<(), String> {
    let text = std::fs::read(plan_file).map_err(|e| format!("cannot read the plan: {e}"))?;
    let _ = std::fs::remove_file(plan_file);
    let plan: services::Plan =
        serde_json::from_slice(&text).map_err(|e| format!("the plan is not valid: {e}"))?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let tmp = std::env::temp_dir();
    let sm = services::system();
    let old_sm = services::legacy_system();
    let old_install = services::legacy_install_dir();
    let sig = services::signature_checker();
    let install = services::install_dir();
    let report = services::apply(
        &plan,
        &exe,
        &services::Env {
            sm: sm.as_ref(),
            sig: sig.as_ref(),
            dl: &services::HttpsDownloader,
            probe: &services::HttpProbe,
            can_download: cfg!(windows),
            tmp: &tmp,
            install_dir: &install,
            legacy: Some(services::Legacy {
                sm: old_sm.as_ref(),
                install_dir: &old_install,
            }),
        },
    );
    let json = serde_json::to_vec(&report).map_err(|e| e.to_string())?;
    moneykeep_server::store::write_private(report_file, &json)?;
    match report.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn run(
    data: PathBuf,
    allow_lan: bool,
    listen: Option<String>,
    key_file: bool,
) -> Result<(), String> {
    Options::for_dir(&data, allow_lan).and_then(|mut o| {
        if let Some(l) = listen {
            o.config.listen = l;
        }
        o.key_home = key_home(key_file);
        moneykeep_server::start(o).map(moneykeep_server::Running::wait)
    })
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let now = Clock::default().now();
    let result = match cli.command {
        Cmd::Init {
            data,
            key_file,
            json,
        } => moneykeep_server::init(&data, key_home(key_file), now).map(|token| {
            if !json {
                println!("Created {}.", data.display());
                println!(
                    "Edit {} (access_team_domain, access_aud), then run: moneykeep-server run --data {}",
                    data.join("server.toml").display(),
                    data.display()
                );
                println!();
            }
            print_token(
                token.as_str(),
                json,
                "Desktop token (shown once; enter it in MoneyKeep > Settings > Phone capture):",
            );
        }),
        Cmd::Configure {
            data,
            team_domain,
            aud,
            listen,
            client_url,
            service_client_id,
        } => configure(&data, team_domain, aud, listen, client_url, service_client_id),
        Cmd::SetAud { data, aud } => set_aud(&data, &aud),
        Cmd::Run {
            data,
            allow_lan,
            listen,
            key_file,
        } => run(data, allow_lan, listen, key_file),
        Cmd::ServiceRun {
            data,
            allow_lan,
            key_file,
        } => {
            // Both branches compile on every system; the Windows service always
            // keeps its inbox key in its data folder.
            if cfg!(windows) {
                services::windows::run_service(data, allow_lan)
            } else {
                run(data, allow_lan, None, key_file)
            }
        }
        Cmd::RotateDesktopToken {
            data,
            key_file,
            json,
        } => moneykeep_server::rotate_desktop_token(&data, key_home(key_file), now).map(|token| {
            print_token(
                token.as_str(),
                json,
                "New desktop token (shown once; the old one no longer works):",
            );
        }),
        Cmd::Status { data, key_file } => {
            moneykeep_server::status(&data, key_home(key_file)).map(|s| println!("{s}"))
        }
        Cmd::Services { action } => match action {
            ServicesCmd::Status => {
                let sm = services::system();
                let old = services::legacy_system();
                serde_json::to_string(&services::status(sm.as_ref(), Some(old.as_ref())))
                    .map(|s| println!("{s}"))
                    .map_err(|e| e.to_string())
            }
            ServicesCmd::Apply { plan, report } => apply_plan(&plan, &report),
        },
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("moneykeep-server: {e}");
            ExitCode::FAILURE
        }
    }
}
