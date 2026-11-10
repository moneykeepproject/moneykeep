//! mobile-capture.md revision 2 acceptance tests 23 and 24 at the service layer, and
//! the installation plan: a fake service manager, signature checker and downloader
//! stand in for the operating system (nothing is installed or downloaded).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use moneykeep_server::services::{
    self, CLOUDFLARED_MSI_URL, Downloader, Env, Plan, Probe, ServiceManager, SignatureChecker,
    State,
};

#[derive(Default)]
struct FakeSm {
    server: RefCell<State>,
    /// The program the service is registered with.
    path: RefCell<Option<PathBuf>>,
    /// Starting fails (a broken new program).
    fail_start: RefCell<bool>,
    cloudflared: RefCell<Option<PathBuf>>,
    service: RefCell<Option<(State, String)>>,
    log: RefCell<Vec<String>>,
    /// Firewall rules present (Windows-like), by name.
    rules: RefCell<Vec<services::FirewallRule>>,
    /// Revision 16b: cloudflared's event-log source key is present; the install
    /// fails with this error (after making the service, like cloudflared does).
    event_log: RefCell<bool>,
    install_error: RefCell<Option<String>>,
    /// The key survives removing the service (as after `sc.exe delete`).
    keep_event_log: RefCell<bool>,
    /// Revision 18: a Windows-like firewall (the scan answers); MoneyKeep's rules
    /// are turned off; the other rules Windows has (its own, by id); the networks.
    firewall: RefCell<bool>,
    rules_disabled: RefCell<bool>,
    other_rules: RefCell<Vec<services::FoundRule>>,
    networks: RefCell<Vec<services::NetProfile>>,
}

impl ServiceManager for FakeSm {
    fn add_firewall_rule(&self, rule: &services::FirewallRule) -> Result<bool, String> {
        services::firewall_script(rule)?;
        self.rules.borrow_mut().retain(|r| r.name != rule.name);
        self.rules.borrow_mut().push(rule.clone());
        Ok(true)
    }
    fn remove_firewall_rule(&self, name: &str) -> Result<bool, String> {
        self.rules.borrow_mut().retain(|r| r.name != name);
        Ok(true)
    }
    fn firewall_scan(
        &self,
        rule_name: &str,
        program: &str,
    ) -> Result<Option<services::FirewallScan>, String> {
        if !*self.firewall.borrow() {
            return Ok(None);
        }
        let named = self
            .rules
            .borrow()
            .iter()
            .filter(|r| r.name == rule_name)
            .map(|r| services::FoundRule {
                id: format!("{{{}}}", r.name.len()),
                display_name: r.name.clone(),
                enabled: !*self.rules_disabled.borrow(),
                action: "Allow".into(),
                direction: "Inbound".into(),
                program: r
                    .program
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
            })
            .collect();
        let program_rules = self
            .other_rules
            .borrow()
            .iter()
            .filter(|r| {
                r.program
                    .to_ascii_lowercase()
                    .ends_with(&program.to_ascii_lowercase())
            })
            .cloned()
            .collect();
        Ok(Some(services::FirewallScan {
            named,
            program_rules,
        }))
    }
    fn network_profiles(&self) -> Result<Vec<services::NetProfile>, String> {
        Ok(self.networks.borrow().clone())
    }
    fn remove_firewall_rule_id(&self, id: &str) -> Result<(), String> {
        self.log.borrow_mut().push(format!("remove rule id {id}"));
        self.other_rules.borrow_mut().retain(|r| r.id != id);
        Ok(())
    }
    fn server_state(&self) -> State {
        *self.server.borrow()
    }
    fn install_server(&self, exe: &Path, args: &[String]) -> Result<(), String> {
        self.log.borrow_mut().push(format!(
            "install_server {} {}",
            exe.display(),
            args.join(" ")
        ));
        *self.path.borrow_mut() = Some(exe.to_path_buf());
        // The program the service now runs: a broken one does not start.
        let broken = std::fs::read(exe).is_ok_and(|b| b == b"BROKEN");
        if broken && *self.fail_start.borrow() {
            *self.server.borrow_mut() = State::Stopped;
            return Ok(());
        }
        *self.server.borrow_mut() = State::Running;
        Ok(())
    }
    fn stop_server(&self, _: std::time::Duration) -> Result<(), String> {
        self.log.borrow_mut().push("stop_server".into());
        *self.server.borrow_mut() = State::Stopped;
        Ok(())
    }
    fn server_path(&self) -> Option<PathBuf> {
        self.path.borrow().clone()
    }
    fn uninstall_server(&self) -> Result<(), String> {
        self.log.borrow_mut().push("uninstall_server".into());
        *self.server.borrow_mut() = State::NotInstalled;
        Ok(())
    }
    fn start_server(&self) -> Result<(), String> {
        self.log.borrow_mut().push("start_server".into());
        Ok(())
    }
    fn cloudflared_path(&self) -> Option<PathBuf> {
        self.cloudflared.borrow().clone()
    }
    fn cloudflared_service(&self) -> Option<(State, String)> {
        self.service.borrow().clone()
    }
    fn install_cloudflared_package(&self, installer: &Path) -> Result<(), String> {
        assert!(installer.is_file(), "the installer exists while it is run");
        self.log.borrow_mut().push("install_package".into());
        *self.cloudflared.borrow_mut() = Some(PathBuf::from(
            "C:/Program Files/cloudflared/cloudflared.exe",
        ));
        Ok(())
    }
    fn install_cloudflared_service(&self, _: &Path, token: &str) -> Result<(), String> {
        self.log
            .borrow_mut()
            .push("install_cloudflared_service".into());
        if *self.event_log.borrow() {
            // The real cloudflared refuses before making the service.
            return Err("cloudflared.exe failed: Cannot install event logger: SYSTEM\\CurrentControlSet\\Services\\EventLog\\Application\\Cloudflared registry key already exists".into());
        }
        *self.service.borrow_mut() = Some((
            State::Running,
            format!("cloudflared.exe tunnel run --token {token}"),
        ));
        *self.event_log.borrow_mut() = true;
        match self.install_error.borrow().clone() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
    fn delete_cloudflared_event_log(&self) -> Result<bool, String> {
        let had = *self.event_log.borrow();
        if had {
            self.log.borrow_mut().push("delete_event_log".into());
        }
        *self.event_log.borrow_mut() = false;
        Ok(had)
    }
    fn uninstall_cloudflared_service(&self, _: &Path) -> Result<(), String> {
        self.log
            .borrow_mut()
            .push("uninstall_cloudflared_service".into());
        *self.service.borrow_mut() = None;
        // `cloudflared service uninstall` removes its event-log source too.
        if !*self.keep_event_log.borrow() {
            *self.event_log.borrow_mut() = false;
        }
        Ok(())
    }
}

struct FakeSig(Result<String, String>);

impl SignatureChecker for FakeSig {
    fn signer(&self, file: &Path) -> Result<String, String> {
        assert!(file.is_file());
        self.0.clone()
    }
}

#[derive(Default)]
struct FakeDl {
    urls: RefCell<Vec<String>>,
}

impl Downloader for FakeDl {
    fn download(&self, url: &str, _: usize) -> Result<Vec<u8>, String> {
        self.urls.borrow_mut().push(url.to_owned());
        Ok(b"MSI installer bytes".to_vec())
    }
}

const SIGNED: &str =
    "CN=\"Cloudflare, Inc.\", O=\"Cloudflare, Inc.\", L=San Francisco, S=California, C=US";

fn plan(tunnel: Option<&str>) -> Plan {
    Plan {
        data_dir: PathBuf::from("/data/capture"),
        install_server: true,
        tunnel_token: tunnel.map(str::to_owned),
        ..Plan::default()
    }
}

/// Healthy when the service runs.
struct FakeProbe<'a>(&'a FakeSm);

impl Probe for FakeProbe<'_> {
    fn healthy(&self, _: &Path) -> bool {
        *self.0.server.borrow() == State::Running
    }
}

#[allow(clippy::too_many_arguments)]
fn run_apply(
    p: &Plan,
    exe: &Path,
    sm: &FakeSm,
    sig: &FakeSig,
    dl: &FakeDl,
    can_download: bool,
    tmp: &Path,
    install: &Path,
) -> services::Report {
    services::apply(
        p,
        exe,
        &Env {
            sm,
            sig,
            dl,
            probe: &FakeProbe(sm),
            can_download,
            tmp,
            install_dir: install,
            legacy: None,
        },
    )
}

/// A stand-in "built" server program.
fn built(dir: &Path, content: &[u8]) -> PathBuf {
    let p = dir.join("build").join(services::program_name());
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, content).unwrap();
    p
}

fn apply(p: &Plan, sm: &FakeSm, sig: &FakeSig, dl: &FakeDl, tmp: &Path) -> services::Report {
    let work = tempfile::tempdir().unwrap();
    let exe = built(work.path(), b"NEW");
    run_apply(
        p,
        &exe,
        sm,
        sig,
        dl,
        true,
        tmp,
        &work.path().join("install"),
    )
}

/// AT24: a downloaded installer with an invalid signature, or signed by someone
/// else, is refused and deleted; a valid Cloudflare signature is installed.
#[test]
fn at24_installer_signature_checked() {
    let tmp = tempfile::tempdir().unwrap();
    for (sig, why) in [
        (Err("NotSigned".to_owned()), "its signature is not valid"),
        (Err("HashMismatch".to_owned()), "its signature is not valid"),
        (
            Ok("CN=Someone Else, O=Someone Else".to_owned()),
            "not Cloudflare, Inc.",
        ),
    ] {
        let sm = FakeSm::default();
        let dl = FakeDl::default();
        let r = apply(&plan(Some("TOKEN-A")), &sm, &FakeSig(sig), &dl, tmp.path());
        assert!(!r.ok);
        let e = r.error.unwrap();
        assert!(
            e.contains("installer was refused") && e.contains(why),
            "{e}"
        );
        assert_eq!(dl.urls.borrow().as_slice(), [CLOUDFLARED_MSI_URL]);
        let log = sm.log.borrow();
        assert!(!log.iter().any(|l| l == "install_package"), "{log:?}");
        assert!(!log.iter().any(|l| l == "install_cloudflared_service"));
        assert_eq!(
            std::fs::read_dir(tmp.path()).unwrap().count(),
            0,
            "installer deleted"
        );
    }
    let sm = FakeSm::default();
    let dl = FakeDl::default();
    let r = apply(
        &plan(Some("TOKEN-A")),
        &sm,
        &FakeSig(Ok(SIGNED.into())),
        &dl,
        tmp.path(),
    );
    assert!(r.ok, "{r:?}");
    assert!(r.cloudflared_service);
    assert_eq!(
        sm.log.borrow()[1..],
        [
            "install_package".to_owned(),
            "install_cloudflared_service".to_owned()
        ]
    );
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    // No download where it is not allowed (Linux and macOS): a clear message.
    let sm = FakeSm::default();
    let work = tempfile::tempdir().unwrap();
    let r = run_apply(
        &plan(Some("TOKEN-A")),
        &built(work.path(), b"NEW"),
        &sm,
        &FakeSig(Ok(SIGNED.into())),
        &FakeDl::default(),
        false,
        tmp.path(),
        &work.path().join("install"),
    );
    assert!(r.error.unwrap().contains("cloudflared is not installed"));
}

/// AT23: an existing cloudflared service with a different tunnel is not replaced;
/// the same tunnel is left as it is.
#[test]
fn at23_other_tunnel_service_not_replaced() {
    let tmp = tempfile::tempdir().unwrap();
    let sm = FakeSm::default();
    *sm.cloudflared.borrow_mut() = Some(PathBuf::from("/usr/bin/cloudflared"));
    *sm.service.borrow_mut() = Some((
        State::Running,
        "\"C:\\cloudflared.exe\" tunnel run --token OTHER-TUNNEL-TOKEN".into(),
    ));
    let dl = FakeDl::default();
    let r = apply(
        &plan(Some("NEW-TOKEN")),
        &sm,
        &FakeSig(Ok(SIGNED.into())),
        &dl,
        tmp.path(),
    );
    assert!(!r.ok);
    assert!(r.error.unwrap().contains("it was not replaced"));
    assert!(!sm.log.borrow().iter().any(|l| l.contains("cloudflared")));
    assert!(
        sm.service
            .borrow()
            .as_ref()
            .unwrap()
            .1
            .contains("OTHER-TUNNEL-TOKEN")
    );
    // The same tunnel (setup resumed): nothing to do.
    let r = apply(
        &plan(Some("OTHER-TUNNEL-TOKEN")),
        &sm,
        &FakeSig(Ok(SIGNED.into())),
        &dl,
        tmp.path(),
    );
    assert!(r.ok);
    assert!(!r.cloudflared_service);
    assert!(dl.urls.borrow().is_empty());
}

/// The plan installs the server with the inbox key in its data folder, on the LAN
/// address only when asked; removal and start; the report never holds the token.
#[test]
fn plan_install_remove_start() {
    let tmp = tempfile::tempdir().unwrap();
    let sm = FakeSm::default();
    *sm.cloudflared.borrow_mut() = Some(PathBuf::from("/usr/bin/cloudflared"));
    let mut p = plan(Some("SECRET-TUNNEL-TOKEN"));
    p.allow_lan = true;
    let r = apply(
        &p,
        &sm,
        &FakeSig(Err("unused".into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(r.ok, "{r:?}");
    let first = sm.log.borrow()[0].clone();
    assert!(
        first.contains("--data /data/capture --key-file --allow-lan"),
        "{first}"
    );
    let report_json = serde_json::to_string(&r).unwrap();
    assert!(!report_json.contains("SECRET-TUNNEL-TOKEN"));
    assert!(!format!("{p:?}").contains("SECRET-TUNNEL-TOKEN"));
    // Remove both.
    let r = apply(
        &Plan {
            data_dir: PathBuf::from("/data/capture"),
            remove_server: true,
            remove_cloudflared: true,
            ..Plan::default()
        },
        &sm,
        &FakeSig(Err("unused".into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(r.ok);
    assert_eq!(sm.server_state(), State::NotInstalled);
    assert!(sm.cloudflared_service().is_none());
    let r = apply(
        &Plan {
            start_server: true,
            ..Plan::default()
        },
        &sm,
        &FakeSig(Err("unused".into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(r.ok);
    assert_eq!(sm.log.borrow().last().unwrap(), "start_server");
    // A plan file round-trips.
    let back: Plan = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(back.tunnel_token.as_deref(), Some("SECRET-TUNNEL-TOKEN"));
}

/// The real downloader refuses hosts other than GitHub's.
#[test]
fn downloader_refuses_other_hosts() {
    let e = services::HttpsDownloader
        .download("https://example.com/cloudflared.msi", 10)
        .unwrap_err();
    assert!(e.contains("not allowed"), "{e}");
    let e = services::HttpsDownloader
        .download("http://github.com/x", 10)
        .unwrap_err();
    assert!(e.contains("not allowed"), "{e}");
}

/// mobile-capture.md AT37: setup registers the service with the install-folder copy,
/// never the build folder; Update server replaces a build-folder registration.
#[test]
fn at37_service_runs_the_install_folder_copy() {
    let work = tempfile::tempdir().unwrap();
    let install = work.path().join("install");
    let exe = built(work.path(), b"VERSION-1");
    let sm = FakeSm::default();
    let r = run_apply(
        &plan(None),
        &exe,
        &sm,
        &FakeSig(Err("x".into())),
        &FakeDl::default(),
        true,
        work.path(),
        &install,
    );
    assert!(r.ok, "{r:?}");
    let registered = sm.server_path().unwrap();
    assert_eq!(registered, install.join(services::program_name()));
    assert_eq!(std::fs::read(&registered).unwrap(), b"VERSION-1");
    // An older install registered with the build folder ...
    *sm.path.borrow_mut() = Some(exe.clone());
    std::fs::write(&exe, b"VERSION-2").unwrap();
    let update = Plan {
        data_dir: PathBuf::from("/data/capture"),
        update_server: true,
        ..Plan::default()
    };
    let r = run_apply(
        &update,
        &exe,
        &sm,
        &FakeSig(Err("x".into())),
        &FakeDl::default(),
        true,
        work.path(),
        &install,
    );
    assert!(r.ok, "{r:?}");
    // ... now runs the install-folder copy.
    assert_eq!(
        sm.server_path().unwrap(),
        install.join(services::program_name())
    );
    assert!(
        r.actions.iter().any(|a| a.contains("the service now runs")),
        "{:?}",
        r.actions
    );
}

/// mobile-capture.md AT38 (service layer): Update server stops, copies, restarts and
/// checks health; a new program that does not start is replaced by the old one.
#[test]
fn at38_update_and_rollback() {
    let work = tempfile::tempdir().unwrap();
    let install = work.path().join("install");
    let target = install.join(services::program_name());
    std::fs::create_dir_all(&install).unwrap();
    std::fs::write(&target, b"OLD").unwrap();
    let sm = FakeSm::default();
    *sm.server.borrow_mut() = State::Running;
    *sm.path.borrow_mut() = Some(target.clone());
    let update = Plan {
        data_dir: PathBuf::from("/data/capture"),
        update_server: true,
        ..Plan::default()
    };
    let exe = built(work.path(), b"NEW");
    let r = run_apply(
        &update,
        &exe,
        &sm,
        &FakeSig(Err("x".into())),
        &FakeDl::default(),
        true,
        work.path(),
        &install,
    );
    assert!(r.ok, "{r:?}");
    assert_eq!(std::fs::read(&target).unwrap(), b"NEW");
    assert!(
        !install
            .join(format!("{}.old", services::program_name()))
            .exists(),
        ".old removed once healthy"
    );
    let log = sm.log.borrow().clone();
    assert_eq!(log[0], "stop_server", "{log:?}");
    assert!(log[1].starts_with("install_server"));
    assert_eq!(sm.server_state(), State::Running);
    // A broken new program: the old one is restored and started.
    *sm.fail_start.borrow_mut() = true;
    let broken = built(work.path(), b"BROKEN");
    let r = run_apply(
        &update,
        &broken,
        &sm,
        &FakeSig(Err("x".into())),
        &FakeDl::default(),
        true,
        work.path(),
        &install,
    );
    assert!(!r.ok);
    assert!(
        r.error
            .unwrap()
            .contains("previous server program was restored")
    );
    assert_eq!(std::fs::read(&target).unwrap(), b"NEW");
    assert_eq!(sm.server_state(), State::Running);
}

#[test]
fn service_command_lines() {
    assert_eq!(
        services::program_of(
            "\"C:\\Program Files\\MoneyKeep\\capture\\moneykeep-server.exe\" service-run --data x"
        ),
        Some(PathBuf::from(
            "C:\\Program Files\\MoneyKeep\\capture\\moneykeep-server.exe"
        ))
    );
    assert_eq!(
        services::program_of("/usr/bin/x run"),
        Some(PathBuf::from("/usr/bin/x"))
    );
    assert!(services::install_dir().ends_with("capture"));
}

/// Healthy when the new service runs and its data folder holds the server.
struct DataProbe<'a>(&'a FakeSm);

impl Probe for DataProbe<'_> {
    fn healthy(&self, data_dir: &Path) -> bool {
        *self.0.server.borrow() == State::Running && data_dir.join("server.toml").is_file()
    }
}

/// An installation from before the rename: the old-name service running the old
/// install folder's program with the old data folder.
struct OldInstall {
    work: tempfile::TempDir,
    old_sm: FakeSm,
    old_install: PathBuf,
    old_data: PathBuf,
    new_install: PathBuf,
    new_data: PathBuf,
}

fn old_install() -> OldInstall {
    let work = tempfile::tempdir().unwrap();
    let old_install = work.path().join("old-name/capture");
    let old_data = work.path().join("old-name-data/capture-server");
    std::fs::create_dir_all(&old_install).unwrap();
    std::fs::write(old_install.join(services::program_name()), b"OLD").unwrap();
    std::fs::create_dir_all(old_data.join("inbox")).unwrap();
    std::fs::write(
        old_data.join("server.toml"),
        b"listen = \"127.0.0.1:8787\"\n",
    )
    .unwrap();
    std::fs::write(old_data.join("inbox.key"), b"KEY").unwrap();
    std::fs::write(old_data.join("inbox/receipt-1.jpg"), vec![7u8; 4096]).unwrap();
    std::fs::write(old_data.join("setup-plan.json"), b"{}").unwrap();
    let old_sm = FakeSm::default();
    *old_sm.server.borrow_mut() = State::Running;
    *old_sm.path.borrow_mut() = Some(old_install.join(services::program_name()));
    OldInstall {
        new_install: work.path().join("new-name/capture"),
        new_data: work.path().join("new-name-data/capture-server"),
        work,
        old_sm,
        old_install,
        old_data,
    }
}

fn migrate(o: &OldInstall, sm: &FakeSm, exe: &Path) -> services::Report {
    let plan = Plan {
        data_dir: o.new_data.clone(),
        update_server: true,
        allow_lan: true,
        legacy_data_dir: Some(o.old_data.clone()),
        ..Plan::default()
    };
    services::apply(
        &plan,
        exe,
        &Env {
            sm,
            sig: &FakeSig(Err("x".into())),
            dl: &FakeDl::default(),
            probe: &DataProbe(sm),
            can_download: false,
            tmp: o.work.path(),
            install_dir: &o.new_install,
            legacy: Some(services::Legacy {
                sm: &o.old_sm,
                install_dir: &o.old_install,
            }),
        },
    )
}

/// branding.md AT8: Update server over an old-name installation: the old service is
/// stopped, the data folder copied and checked, the new service installed from the
/// new install folder with the new data folder and the same arguments, healthy; then
/// the old service, data folder and install folder are removed.
#[test]
fn branding_at8_update_migrates_the_old_name_installation() {
    let o = old_install();
    let exe = built(o.work.path(), b"NEW");
    let sm = FakeSm::default();
    let r = migrate(&o, &sm, &exe);
    assert!(r.ok, "{r:?}");
    // New service, new folders.
    let target = o.new_install.join(services::program_name());
    assert_eq!(sm.server_path().unwrap(), target);
    assert_eq!(std::fs::read(&target).unwrap(), b"NEW");
    assert_eq!(sm.server_state(), State::Running);
    let installed = sm.log.borrow()[0].clone();
    assert!(
        installed.contains(&format!("--data {}", o.new_data.display())),
        "{installed}"
    );
    assert!(installed.contains("--key-file --allow-lan"), "{installed}");
    assert_eq!(std::fs::read(o.new_data.join("inbox.key")).unwrap(), b"KEY");
    assert_eq!(
        std::fs::read(o.new_data.join("inbox/receipt-1.jpg")).unwrap(),
        vec![7u8; 4096]
    );
    assert!(
        !o.new_data.join("setup-plan.json").exists(),
        "hand-over files stay behind"
    );
    // Old removed.
    assert_eq!(
        *o.old_sm.log.borrow(),
        ["stop_server".to_owned(), "uninstall_server".to_owned()]
    );
    assert_eq!(o.old_sm.server_state(), State::NotInstalled);
    assert!(!o.old_data.exists());
    assert!(!o.old_install.exists());
    assert!(
        !o.work.path().join("old-name").exists(),
        "empty parent removed"
    );
    assert!(
        r.actions.iter().any(|a| a.contains("MoneyKeepCapture")),
        "{:?}",
        r.actions
    );
    // A later Update server is an ordinary update.
    let again = migrate(&o, &sm, &exe);
    assert!(again.ok, "{again:?}");
    assert!(
        again
            .actions
            .iter()
            .any(|a| a == "capture server updated and running")
    );
}

/// branding.md AT8: when the new server does not answer, the new service and the
/// copies are removed and the old service is started again; the old installation is
/// untouched.
#[test]
fn branding_at8_failed_migration_restores_the_old_service() {
    let o = old_install();
    let broken = built(o.work.path(), b"BROKEN");
    let sm = FakeSm::default();
    *sm.fail_start.borrow_mut() = true;
    let r = migrate(&o, &sm, &broken);
    assert!(!r.ok);
    let e = r.error.unwrap();
    assert!(e.contains("did not answer its health check"), "{e}");
    assert!(e.contains("started again"), "{e}");
    assert_eq!(
        sm.server_state(),
        State::NotInstalled,
        "new service removed"
    );
    assert_eq!(
        *o.old_sm.log.borrow(),
        ["stop_server".to_owned(), "start_server".to_owned()]
    );
    assert!(!o.new_data.exists(), "copies removed");
    assert_eq!(std::fs::read(o.old_data.join("inbox.key")).unwrap(), b"KEY");
    assert!(o.old_data.join("inbox/receipt-1.jpg").is_file());
    assert_eq!(
        std::fs::read(o.old_install.join(services::program_name())).unwrap(),
        b"OLD"
    );
}

/// The status reports an old-name service, so the desktop's light can say so.
#[test]
fn status_reports_the_old_name() {
    let sm = FakeSm::default();
    let old = FakeSm::default();
    assert!(!services::status(&sm, Some(&old)).old_name);
    *old.server.borrow_mut() = State::Stopped;
    assert!(services::status(&sm, Some(&old)).old_name);
    assert!(!services::status(&sm, None).old_name);
}

/// mobile-capture.md revision 10, test 71 (service layer): the Wi-Fi firewall rule
/// is for the two ports and the Private and Domain profiles only (never Public),
/// limited to the installed server; Remove Wi-Fi capture takes it away.
#[test]
fn at71_firewall_rule_private_and_domain_only() {
    let rule = services::FirewallRule {
        name: "MoneyKeep capture (Wi-Fi)".into(),
        ports: vec![14443, 14080],
        profiles: vec!["Private".into(), "Domain".into(), "Public".into()],
        program: None,
    };
    assert_eq!(rule.safe_profiles(), vec!["Private", "Domain"]);
    let script = services::firewall_script(&rule).unwrap();
    assert!(script.contains("New-NetFirewallRule -DisplayName 'MoneyKeep capture (Wi-Fi)'"));
    assert!(script.contains("-Direction Inbound -Action Allow"));
    assert!(script.contains("-Protocol TCP -LocalPort 14443,14080 -Profile Private,Domain"));
    assert!(!script.contains("Public"));
    let only_public = services::FirewallRule {
        profiles: vec!["Public".into()],
        ..rule.clone()
    };
    assert!(services::firewall_script(&only_public).is_err());
    assert!(services::firewall_remove_script("O'Neil").contains("'O''Neil'"));
    // Through a plan: added after the service, with its program.
    let sm = FakeSm::default();
    let tmp = tempfile::tempdir().unwrap();
    let p = Plan {
        data_dir: PathBuf::from("/data/capture"),
        install_server: true,
        firewall_rule: Some(services::FirewallRule {
            profiles: vec!["Private".into(), "Domain".into()],
            ..rule.clone()
        }),
        ..Plan::default()
    };
    let r = apply(
        &p,
        &sm,
        &FakeSig(Ok(SIGNED.into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(r.ok, "{r:?}");
    assert!(
        r.actions
            .iter()
            .any(|a| a.contains("Private and Domain networks only")),
        "{r:?}"
    );
    let added = sm.rules.borrow()[0].clone();
    assert!(added.program.is_some(), "limited to the installed server");
    let p = Plan {
        data_dir: PathBuf::from("/data/capture"),
        remove_firewall_rule: Some("MoneyKeep capture (Wi-Fi)".into()),
        ..Plan::default()
    };
    let r = apply(
        &p,
        &sm,
        &FakeSig(Ok(SIGNED.into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(r.ok);
    assert!(sm.rules.borrow().is_empty());
}

/// The address lists of each system are read with their adapters.
#[test]
fn local_address_lists_are_parsed() {
    let w = services::parse_windows_addresses(
        r#"[{"address":"192.168.1.20","adapter":"Wi-Fi","mac":"A4-B1-C2-D3-E4-F5","profile":"Private","dhcp":true},
            {"address":"127.0.0.1","adapter":"Loopback","mac":"","profile":"","dhcp":false}]"#,
    );
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].mac, "a4:b1:c2:d3:e4:f5");
    let l = services::parse_ip_addr(
        "1: lo    inet 127.0.0.1/8 scope host lo\n2: wlan0    inet 192.168.1.20/24 brd 192.168.1.255 scope global dynamic wlan0\n",
        |a| format!("mac-of-{a}"),
    );
    assert_eq!(l.len(), 1);
    assert_eq!((l[0].adapter.as_str(), l[0].dhcp), ("wlan0", true));
    assert_eq!(l[0].mac, "mac-of-wlan0");
    let m = services::parse_ifconfig(
        "lo0: flags=8049<UP>\n\tinet 127.0.0.1 netmask 0xff000000\nen0: flags=8863<UP>\n\tether aa:bb:cc:dd:ee:ff\n\tinet 10.0.0.7 netmask 0xffffff00\n",
    );
    assert_eq!(m.len(), 1);
    assert_eq!(
        (m[0].adapter.as_str(), m[0].mac.as_str()),
        ("en0", "aa:bb:cc:dd:ee:ff")
    );
}

// ----- mobile-capture.md revision 16 ----------------------------------------------------------

const OLD_TUNNEL: &str = "0d5c0a2e-6f1b-4c3d-9e8f-112233445566";

/// A tunnel token as Cloudflare hands it out: base64 of `{"a", "t", "s"}`.
fn token_for(tunnel: &str) -> String {
    use base64::Engine as _;
    let json = format!(r#"{{"a":"acc1","t":"{tunnel}","s":"c2VjcmV0LXNlY3JldA=="}}"#);
    base64::engine::general_purpose::STANDARD.encode(json)
}

/// Test 88 (this computer): the service's tunnel and account come from its
/// command line (Windows service, systemd unit, launchd plist), never its secret.
#[test]
fn r16_service_tunnel_from_its_command_line() {
    let token = token_for(OLD_TUNNEL);
    for line in [
        format!(
            "\"C:\\Program Files (x86)\\cloudflared\\cloudflared.exe\" tunnel run --token {token}"
        ),
        format!("ExecStart=/usr/bin/cloudflared --no-autoupdate tunnel run --token={token}\n"),
        format!(
            "<array>\n<string>/opt/homebrew/bin/cloudflared</string>\n<string>tunnel</string>\n<string>run</string>\n<string>--token</string>\n<string>{token}</string>\n</array>"
        ),
    ] {
        let (t, a) = services::tunnel_of(&line);
        assert_eq!(t.as_deref(), Some(OLD_TUNNEL), "{line}");
        assert_eq!(a.as_deref(), Some("acc1"));
    }
    // A tunnel id written out (a config-file tunnel).
    let (t, a) = services::tunnel_of(
        "cloudflared.exe --config C:\\cf\\config.yml tunnel run 0D5C0A2E-6F1B-4C3D-9E8F-112233445566",
    );
    assert_eq!(t.as_deref(), Some(OLD_TUNNEL));
    assert_eq!(a, None);
    // Unknown.
    assert_eq!(
        services::tunnel_of("cloudflared.exe tunnel run --token NOT-A-TOKEN"),
        (None, None)
    );
    // `services status` reports it.
    let sm = FakeSm::default();
    *sm.service.borrow_mut() = Some((
        State::Running,
        format!("cloudflared.exe tunnel run --token {token}"),
    ));
    let st = services::status(&sm, None);
    assert_eq!(st.cloudflared_tunnel.as_deref(), Some(OLD_TUNNEL));
    assert_eq!(st.cloudflared_account.as_deref(), Some("acc1"));
    assert!(!serde_json::to_string(&st).unwrap().contains(&token));
}

/// Test 88 (this computer): Replace removes the service of the deleted tunnel and
/// installs cloudflared for the new one in the same run; a service running any
/// other tunnel is still never replaced.
#[test]
fn r16_replace_the_service_of_a_deleted_tunnel() {
    let tmp = tempfile::tempdir().unwrap();
    let old = token_for(OLD_TUNNEL);
    let fresh = |sm: &FakeSm| {
        *sm.cloudflared.borrow_mut() = Some(PathBuf::from("C:/cloudflared.exe"));
        *sm.service.borrow_mut() = Some((
            State::Running,
            format!("\"C:\\cloudflared.exe\" tunnel run --token {old}"),
        ));
    };
    // Named for replacing: replaced.
    let sm = FakeSm::default();
    fresh(&sm);
    let mut p = plan(Some("NEW-TOKEN"));
    p.replace_cloudflared_tunnel = Some(OLD_TUNNEL.into());
    let r = apply(
        &p,
        &sm,
        &FakeSig(Ok(SIGNED.into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(r.ok, "{r:?}");
    assert!(r.cloudflared_replaced && r.cloudflared_service);
    let log = sm.log.borrow().clone();
    let un = log
        .iter()
        .position(|l| l == "uninstall_cloudflared_service");
    let ins = log.iter().position(|l| l == "install_cloudflared_service");
    assert!(un.unwrap() < ins.unwrap(), "{log:?}");
    assert!(
        sm.service
            .borrow()
            .as_ref()
            .unwrap()
            .1
            .contains("NEW-TOKEN")
    );
    assert!(
        r.actions
            .iter()
            .any(|a| a == "cloudflared service of a deleted tunnel removed")
    );
    // Another tunnel than the one named: not replaced.
    let sm = FakeSm::default();
    fresh(&sm);
    let mut p = plan(Some("NEW-TOKEN"));
    p.replace_cloudflared_tunnel = Some("11111111-2222-3333-4444-555555555555".into());
    let r = apply(
        &p,
        &sm,
        &FakeSig(Ok(SIGNED.into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(!r.ok);
    assert!(r.error.unwrap().contains("it was not replaced"));
    assert!(!sm.log.borrow().iter().any(|l| l.contains("cloudflared")));
}

/// mobile-capture.md revision 17 (Start over): one plan removes the services, the
/// firewall rule and empties the data folder; a `cloudflared` service is removed
/// only while it runs the tunnel the desktop named.
#[test]
fn r17_start_over_plan() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("capture-server");
    std::fs::create_dir_all(data.join("certs")).unwrap();
    std::fs::write(data.join("server.toml"), b"listen = \"127.0.0.1:8787\"\n").unwrap();
    std::fs::write(data.join("certs").join("ca.pem"), b"CA").unwrap();
    std::fs::write(data.join("setup-report.json"), b"{}").unwrap();
    let token = |t: &str| {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .encode(format!("{{\"a\":\"acc1\",\"t\":\"{t}\",\"s\":\"x\"}}"))
    };
    let other = "11111111-2222-3333-4444-555555555555";
    let mine = "0d5c0a2e-6f1b-4c3d-9e8f-112233445566";
    let sm = FakeSm::default();
    *sm.server.borrow_mut() = State::Running;
    *sm.cloudflared.borrow_mut() = Some(PathBuf::from("C:/cf/cloudflared.exe"));
    *sm.service.borrow_mut() = Some((
        State::Running,
        format!("cloudflared.exe tunnel run --token {}", token(other)),
    ));
    let plan = Plan {
        data_dir: data.clone(),
        remove_server: true,
        remove_cloudflared: true,
        remove_cloudflared_tunnel: Some(mine.into()),
        remove_firewall_rule: Some("MoneyKeep phone capture (Wi-Fi)".into()),
        clear_data_dir: true,
        ..Plan::default()
    };
    let r = apply(
        &plan,
        &sm,
        &FakeSig(Err("unused".into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(r.ok, "{r:?}");
    assert!(
        sm.cloudflared_service().is_some(),
        "another tunnel's service is kept"
    );
    assert!(r.actions.iter().any(|a| a.contains("kept")), "{r:?}");
    assert_eq!(sm.server_state(), State::NotInstalled);
    assert!(!data.join("server.toml").exists() && !data.join("certs").exists());
    assert!(
        data.join("setup-report.json").exists(),
        "the helper's own report stays"
    );
    // The service of the named tunnel goes.
    *sm.service.borrow_mut() = Some((
        State::Running,
        format!("cloudflared.exe tunnel run --token {}", token(mine)),
    ));
    let r = apply(
        &plan,
        &sm,
        &FakeSig(Err("unused".into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(r.ok, "{r:?}");
    assert!(sm.cloudflared_service().is_none());
}

/// Test 98 (this computer): emptying the data folder touches nothing beside it —
/// books and backups next to it are byte-for-byte unchanged — and a folder that
/// is not the capture server's is refused.
#[test]
fn r17_t98_clearing_leaves_books_and_backups() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("capture-server");
    std::fs::create_dir_all(data.join("inbox")).unwrap();
    std::fs::write(data.join("inbox").join("a.json"), b"{}").unwrap();
    let book = root.path().join("Household.moneykeep");
    let backups = root.path().join("MoneyKeep Backups");
    std::fs::create_dir_all(&backups).unwrap();
    let backup = backups.join("Household 2026-11-09.moneykeep");
    std::fs::write(&book, b"BOOK BYTES \x00\x01").unwrap();
    std::fs::write(&backup, b"BACKUP BYTES \x02").unwrap();
    let n = services::clear_data_dir(&data).unwrap();
    assert_eq!(n, 1);
    assert_eq!(std::fs::read(&book).unwrap(), b"BOOK BYTES \x00\x01");
    assert_eq!(std::fs::read(&backup).unwrap(), b"BACKUP BYTES \x02");
    let e = services::clear_data_dir(&backups).unwrap_err();
    assert!(e.contains("does not look like"), "{e}");
    assert!(backup.exists());
    assert_eq!(
        services::clear_data_dir(&root.path().join("missing")).unwrap(),
        0
    );
}

/// Test 89b (revision 16b): with cloudflared's event-log key present and no service,
/// the step deletes it before installing; an install that reports only the
/// event-logger error while the service now exists counts as installed; another
/// error still fails; removing the service removes the key too.
#[test]
fn r16b_t89b_stale_event_log_key() {
    let tmp = tempfile::tempdir().unwrap();
    let sm = FakeSm::default();
    *sm.cloudflared.borrow_mut() = Some(PathBuf::from("C:/cf/cloudflared.exe"));
    *sm.event_log.borrow_mut() = true;
    let plan = Plan {
        data_dir: PathBuf::from("/data/capture-server"),
        install_server: true,
        tunnel_token: Some("TOKEN".into()),
        ..Plan::default()
    };
    let r = apply(
        &plan,
        &sm,
        &FakeSig(Err("unused".into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(r.ok, "{r:?}");
    let log = sm.log.borrow().clone();
    let del = log.iter().position(|l| l == "delete_event_log").unwrap();
    let inst = log
        .iter()
        .position(|l| l == "install_cloudflared_service")
        .unwrap();
    assert!(del < inst, "{log:?}");
    assert!(
        r.actions
            .iter()
            .any(|a| a.contains("stale cloudflared event-log entry removed"))
    );
    // An event-logger-only error with the service present: installed, with a note.
    let sm = FakeSm::default();
    *sm.cloudflared.borrow_mut() = Some(PathBuf::from("C:/cf/cloudflared.exe"));
    *sm.install_error.borrow_mut() = Some(
        "cloudflared.exe failed: Cannot install event logger: SYSTEM\\CurrentControlSet\\Services\\EventLog\\Application\\Cloudflared registry key already exists".into(),
    );
    let r = apply(
        &plan,
        &sm,
        &FakeSig(Err("unused".into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(r.ok, "{r:?}");
    assert!(r.cloudflared_service);
    assert!(r.actions.iter().any(|a| a.starts_with("note:")), "{r:?}");
    // Any other error fails.
    let sm = FakeSm::default();
    *sm.cloudflared.borrow_mut() = Some(PathBuf::from("C:/cf/cloudflared.exe"));
    *sm.install_error.borrow_mut() = Some("cloudflared.exe failed: access denied".into());
    let r = apply(
        &plan,
        &sm,
        &FakeSig(Err("unused".into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(!r.ok);
    // Removing the service (Remove, Start over) removes the key with it.
    let sm = FakeSm::default();
    *sm.cloudflared.borrow_mut() = Some(PathBuf::from("C:/cf/cloudflared.exe"));
    *sm.service.borrow_mut() = Some((State::Running, "cloudflared.exe tunnel run".into()));
    *sm.event_log.borrow_mut() = true;
    *sm.keep_event_log.borrow_mut() = true;
    let r = apply(
        &Plan {
            data_dir: PathBuf::from("/data/capture-server"),
            remove_cloudflared: true,
            ..Plan::default()
        },
        &sm,
        &FakeSig(Err("unused".into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(r.ok, "{r:?}");
    assert!(!*sm.event_log.borrow());
    assert!(
        r.actions
            .iter()
            .any(|a| a == "cloudflared event-log entry removed")
    );
    assert!(services::event_logger_only(
        "Cannot install event logger: SYSTEM\\...\\Cloudflared registry key already exists"
    ));
    assert_eq!(
        services::CLOUDFLARED_EVENT_LOG_KEY,
        r"HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\Cloudflared"
    );
}

fn windows_rule(id: &str, action: &str, program: &str) -> services::FoundRule {
    services::FoundRule {
        id: id.into(),
        display_name: "moneykeep-server.exe".into(),
        enabled: true,
        action: action.into(),
        direction: "Inbound".into(),
        program: program.into(),
    }
}

/// mobile-capture.md test 106 (service layer, a fake for the firewall calls): a
/// missing or disabled rule is reported and put back with the right ports and
/// profiles; Windows' Block rules for moneykeep-server.exe are reported and removed,
/// its Allow rules and other programs' rules left alone; a Public network is
/// reported.
#[test]
fn t106_firewall_check_and_repair() {
    let sm = FakeSm::default();
    // No firewall MoneyKeep manages: nothing to report.
    let c = services::firewall_check(&sm, "MoneyKeep capture (Wi-Fi)");
    assert!(!c.managed);
    *sm.firewall.borrow_mut() = true;
    let exe = r"C:\Program Files\MoneyKeep\capture\moneykeep-server.exe";
    *sm.other_rules.borrow_mut() = vec![
        windows_rule("{block-tcp}", "Block", exe),
        windows_rule("{allow-udp}", "Allow", exe),
        windows_rule("{other}", "Block", r"C:\Tools\other.exe"),
        services::FoundRule {
            direction: "Outbound".into(),
            ..windows_rule("{out}", "Block", exe)
        },
    ];
    *sm.networks.borrow_mut() = vec![
        services::NetProfile {
            name: "Cafe Wi-Fi".into(),
            interface: "Wi-Fi".into(),
            category: "Public".into(),
        },
        services::NetProfile {
            name: "Home".into(),
            interface: "Ethernet".into(),
            category: "Private".into(),
        },
    ];
    let c = services::firewall_check(&sm, "MoneyKeep capture (Wi-Fi)");
    assert!(c.managed);
    assert_eq!(c.rule, services::RuleState::Missing);
    let blocks: Vec<&str> = c.block_rules.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(
        blocks,
        vec!["{block-tcp}"],
        "inbound Block for the server only"
    );
    assert_eq!(c.public_networks, vec!["Cafe Wi-Fi".to_owned()]);
    // The JSON MoneyKeep reads.
    let v = serde_json::to_value(&c).unwrap();
    assert_eq!(v["rule"], "missing");
    assert_eq!(v["block_rules"][0]["action"], "Block");
    // The installer's repair: Wi-Fi capture on, the rule put back.
    let mut config = moneykeep_server::Config::default();
    let none = services::repair_firewall(&sm, &config).unwrap();
    assert!(none[0].contains("Wi-Fi capture is off"), "{none:?}");
    assert!(sm.rules.borrow().is_empty());
    config.wifi_address = "192.168.1.20".into();
    let done = services::repair_firewall(&sm, &config).unwrap();
    assert!(done[0].contains("put back"), "{done:?}");
    let rule = sm.rules.borrow()[0].clone();
    assert_eq!(rule.name, "MoneyKeep capture (Wi-Fi)");
    assert_eq!(rule.ports, vec![14443, 14080]);
    assert_eq!(
        rule.profiles,
        vec!["Private".to_owned(), "Domain".to_owned()]
    );
    assert_eq!(
        services::firewall_check(&sm, "MoneyKeep capture (Wi-Fi)").rule,
        services::RuleState::Ok
    );
    // Disabled counts too.
    *sm.rules_disabled.borrow_mut() = true;
    assert_eq!(
        services::firewall_check(&sm, "MoneyKeep capture (Wi-Fi)").rule,
        services::RuleState::Disabled
    );
    *sm.rules_disabled.borrow_mut() = false;
    // Fix (a plan): the Block rule goes; an Allow rule named in the plan is left.
    let tmp = tempfile::tempdir().unwrap();
    let p = Plan {
        data_dir: PathBuf::from("/data/capture"),
        remove_block_rules: vec!["{block-tcp}".into(), "{allow-udp}".into()],
        ..Plan::default()
    };
    let r = apply(
        &p,
        &sm,
        &FakeSig(Ok(SIGNED.into())),
        &FakeDl::default(),
        tmp.path(),
    );
    assert!(r.ok, "{r:?}");
    let left: Vec<String> = sm
        .other_rules
        .borrow()
        .iter()
        .map(|r| r.id.clone())
        .collect();
    assert_eq!(left, vec!["{allow-udp}", "{other}", "{out}"]);
    assert!(r.actions[0].contains("Block rule"), "{r:?}");
    assert!(r.actions[1].contains("left alone"), "{r:?}");
    assert!(
        services::firewall_check(&sm, "MoneyKeep capture (Wi-Fi)")
            .block_rules
            .is_empty()
    );
}

/// Revision 18: PowerShell's JSON for the firewall and the networks (one element
/// comes without its list).
#[test]
fn t106_windows_firewall_json_is_read() {
    let scan = services::parse_firewall_scan(
        r#"{"named":{"id":"{a}","display_name":"MoneyKeep capture (Wi-Fi)","enabled":false,"action":"Allow","direction":"Inbound","program":""},"program_rules":[{"id":"TCP Query User{x}","display_name":"moneykeep-server.exe","enabled":true,"action":"Block","direction":"Inbound","program":"C:\\Program Files\\MoneyKeep\\moneykeep-server.exe"},{"id":"UDP{y}","display_name":"moneykeep-server.exe","enabled":true,"action":"Allow","direction":"Inbound","program":"C:\\Program Files\\MoneyKeep\\MONEYKEEP-SERVER.EXE"}]}"#,
    )
    .unwrap();
    assert_eq!(scan.named.len(), 1);
    assert!(!scan.named[0].enabled);
    assert_eq!(scan.program_rules.len(), 2);
    assert_eq!(
        services::parse_firewall_scan("").unwrap(),
        services::FirewallScan::default()
    );
    assert!(services::parse_firewall_scan("not json").is_err());
    let n = services::parse_network_profiles(
        r#"{"name":"Home","interface":"Wi-Fi","category":"Private"}"#,
    )
    .unwrap();
    assert_eq!(n[0].category, "Private");
    let n = services::parse_network_profiles(
        r#"[{"name":"A","interface":"Wi-Fi","category":"Public"},{"name":"B","interface":"Ethernet","category":"DomainAuthenticated"}]"#,
    )
    .unwrap();
    assert_eq!(n.len(), 2);
    let script = services::firewall_scan_script("O'Neil", "moneykeep-server.exe");
    assert!(script.contains("-DisplayName 'O''Neil'"), "{script}");
    assert!(script.contains("-ieq 'moneykeep-server.exe'"), "{script}");
    assert!(script.contains("ConvertTo-Json"), "{script}");
    assert!(!script.contains("Remove-"), "the check only reads");
    assert!(services::NETWORK_PROFILES_SCRIPT.contains("Get-NetConnectionProfile"));
    assert_eq!(
        services::firewall_remove_id_script("{a'b}"),
        "Remove-NetFirewallRule -Name '{a''b}' -ErrorAction Stop"
    );
}
