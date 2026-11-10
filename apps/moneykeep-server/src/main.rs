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
    /// This program's versions as JSON: {"version", "capture_version", "has_app"}
    /// (release-packaging.md: `cargo xtask release` checks them).
    Version,
    /// Wi-Fi capture (MoneyKeep's Wi-Fi setup, mobile-capture.md revision 10).
    Wifi {
        #[command(subcommand)]
        action: WifiCmd,
    },
}

#[derive(Debug, Subcommand)]
enum WifiCmd {
    /// Print this computer's network addresses (adapter, MAC address, network
    /// profile) as JSON.
    Addresses,
    /// Turn Wi-Fi capture on at this address: server.toml, the certificate
    /// authority and the server certificate (keys in the credential store, or
    /// sealed files with --key-file). Prints what was made as JSON. The server
    /// reads it when it next starts.
    Configure {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        address: String,
        /// A local name for the address, e.g. moneykeep.home.arpa.
        #[arg(long, default_value = "")]
        name: String,
        #[arg(long, default_value_t = mk_capture_api::DEFAULT_WIFI_HTTPS_PORT)]
        https_port: u16,
        #[arg(long, default_value_t = mk_capture_api::DEFAULT_WIFI_HTTP_PORT)]
        http_port: u16,
        #[arg(long)]
        key_file: bool,
        /// The computer's name in the certificate authority's name.
        #[arg(long)]
        computer: Option<String>,
    },
    /// Turn Wi-Fi capture off: server.toml, the certificates and their keys.
    Remove {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        key_file: bool,
    },
    /// Check that the Wi-Fi address answers over HTTPS with this server's
    /// certificate; prints {"ok": bool, "error": …}.
    Check {
        #[arg(long)]
        data: PathBuf,
        /// Keep trying for this many seconds (the service may be starting).
        #[arg(long, default_value_t = 0)]
        wait: u64,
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
    /// Print the firewall check as JSON (mobile-capture.md revision 18): Wi-Fi
    /// capture's rule (ok, missing or disabled), Windows' own Block rules for this
    /// program, and the networks Windows treats as Public. Reads only.
    FirewallCheck {
        /// The rule's name.
        #[arg(long, default_value = mk_capture_api::FIREWALL_RULE)]
        rule: String,
    },
    /// Put Wi-Fi capture's firewall rule back when Wi-Fi capture is on in this data
    /// folder's server.toml and the rule is missing or disabled (the installer runs
    /// this as administrator). Prints what was done as JSON.
    RepairFirewall {
        #[arg(long)]
        data: PathBuf,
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

fn wifi_configure(
    data: &Path,
    address: &str,
    name: &str,
    ports: (u16, u16),
    key_file: bool,
    computer: Option<String>,
) -> Result<(), String> {
    use moneykeep_server::wifi;
    let ip = wifi::check_address(address)?;
    let name = wifi::check_name(name)?;
    if !wifi::address_present(ip) {
        return Err(format!(
            "This computer does not have the address {ip} now. Check that it is connected to the network, or choose another address."
        ));
    }
    let path = data.join(moneykeep_server::config::CONFIG_FILE);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let current = Config::parse(&text)
        .ok()
        .and_then(|c| c.wifi().ok().flatten());
    // A port our own running server holds is not "in use by another program".
    for (port, other) in [(ports.0, ports.1), (ports.1, ports.0)] {
        let ours = current
            .as_ref()
            .is_some_and(|c| c.target.ip == ip && (c.https_port == port || c.http_port == port));
        if !ours {
            wifi::check_port(ip, port, other)?;
        }
    }
    let new = moneykeep_server::config::with_wifi(
        &text,
        Some((
            &ip.to_string(),
            name.as_deref().unwrap_or(""),
            ports.0,
            ports.1,
        )),
    )?;
    let secrets = moneykeep_server::secrets::Secrets::open(data, key_home(key_file), None)?;
    let computer = computer
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(wifi::computer_name);
    let target = wifi::Target { ip, name };
    let m = wifi::ensure(data, &secrets, &target, &computer, Clock::default().now())?;
    moneykeep_server::store::write_private(&path, new.as_bytes())?;
    println!(
        "{}",
        serde_json::json!({
            "address": ip.to_string(),
            "name": target.name,
            "https_port": ports.0,
            "http_port": ports.1,
            "ca_name": m.info.ca_name,
            "fingerprint": m.info.fingerprint,
            "ca_created": m.ca_created,
            "renewed": m.renewed,
            "ca_not_after": m.info.ca_not_after,
            "cert_not_before": m.info.cert_not_before,
            "cert_not_after": m.info.cert_not_after,
            "keys": secrets.location(wifi::CA_KEY),
        })
    );
    Ok(())
}

fn wifi_remove(data: &Path, key_file: bool) -> Result<(), String> {
    let path = data.join(moneykeep_server::config::CONFIG_FILE);
    let mut actions = Vec::new();
    if let Ok(text) = std::fs::read_to_string(&path) {
        let new = moneykeep_server::config::with_wifi(&text, None)?;
        moneykeep_server::store::write_private(&path, new.as_bytes())?;
        actions.push("Wi-Fi capture turned off in server.toml".to_owned());
    }
    let secrets = moneykeep_server::secrets::Secrets::open(data, key_home(key_file), None)?;
    actions.extend(moneykeep_server::wifi::remove(data, &secrets));
    println!("{}", serde_json::json!({ "actions": actions }));
    Ok(())
}

fn wifi_check(data: &Path, wait: u64) -> Result<(), String> {
    use moneykeep_server::wifi;
    let text = std::fs::read_to_string(data.join(moneykeep_server::config::CONFIG_FILE))
        .map_err(|e| format!("cannot read server.toml: {e}"))?;
    let w = Config::parse(&text)?
        .wifi()?
        .ok_or("Wi-Fi capture is not turned on in server.toml")?;
    let ca = std::fs::read_to_string(data.join(wifi::CA_CERT_FILE))
        .ok()
        .and_then(|t| wifi::from_pem(&t))
        .ok_or("the Wi-Fi certificate authority is missing")?;
    let addr = std::net::SocketAddr::from((w.target.ip, w.https_port));
    let started = std::time::Instant::now();
    let result = loop {
        let r = wifi::https_get(
            addr,
            &w.target.ip.to_string(),
            &ca,
            mk_capture_api::HEALTH_PATH,
        );
        match r {
            Ok((200, _)) => break Ok(()),
            Ok((s, _)) => break Err(format!("the server answered HTTP {s}")),
            Err(e) if started.elapsed().as_secs() >= wait => break Err(e),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(500)),
        }
    };
    println!(
        "{}",
        serde_json::json!({ "ok": result.is_ok(), "error": result.err() })
    );
    Ok(())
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
            ServicesCmd::FirewallCheck { rule } => {
                let sm = services::system();
                serde_json::to_string(&services::firewall_check(sm.as_ref(), &rule))
                    .map(|s| println!("{s}"))
                    .map_err(|e| e.to_string())
            }
            ServicesCmd::RepairFirewall { data } => {
                let path = data.join(moneykeep_server::config::CONFIG_FILE);
                match std::fs::read_to_string(&path) {
                    // No server here: nothing to repair.
                    Err(_) => {
                        println!("{}", serde_json::json!({"actions": ["no capture server here"]}));
                        Ok(())
                    }
                    Ok(text) => Config::parse(&text).and_then(|c| {
                        let sm = services::system();
                        services::repair_firewall(sm.as_ref(), &c)
                            .map(|a| println!("{}", serde_json::json!({ "actions": a })))
                    }),
                }
            }
        },
        Cmd::Version => {
            println!("{}", moneykeep_server::version_json());
            Ok(())
        }
        Cmd::Wifi { action } => match action {
            WifiCmd::Addresses => serde_json::to_string(&services::local_addresses())
                .map(|s| println!("{s}"))
                .map_err(|e| e.to_string()),
            WifiCmd::Configure {
                data,
                address,
                name,
                https_port,
                http_port,
                key_file,
                computer,
            } => wifi_configure(
                &data,
                &address,
                &name,
                (https_port, http_port),
                key_file,
                computer,
            ),
            WifiCmd::Remove { data, key_file } => wifi_remove(&data, key_file),
            WifiCmd::Check { data, wait } => wifi_check(&data, wait),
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
