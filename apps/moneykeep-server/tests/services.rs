//! mobile-capture.md revision 2 acceptance tests 23 and 24 at the service layer, and
//! the installation plan: a fake service manager, signature checker and downloader
//! stand in for the operating system (nothing is installed or downloaded).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use moneykeep_server::services::{
    self, CLOUDFLARED_MSI_URL, Downloader, Plan, ServiceManager, SignatureChecker, State,
};

#[derive(Default)]
struct FakeSm {
    server: RefCell<State>,
    cloudflared: RefCell<Option<PathBuf>>,
    service: RefCell<Option<(State, String)>>,
    log: RefCell<Vec<String>>,
}

impl ServiceManager for FakeSm {
    fn server_state(&self) -> State {
        *self.server.borrow()
    }
    fn install_server(&self, exe: &Path, args: &[String]) -> Result<(), String> {
        self.log.borrow_mut().push(format!(
            "install_server {} {}",
            exe.display(),
            args.join(" ")
        ));
        *self.server.borrow_mut() = State::Running;
        Ok(())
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
        *self.service.borrow_mut() = Some((
            State::Running,
            format!("cloudflared.exe tunnel run --token {token}"),
        ));
        Ok(())
    }
    fn uninstall_cloudflared_service(&self, _: &Path) -> Result<(), String> {
        self.log
            .borrow_mut()
            .push("uninstall_cloudflared_service".into());
        *self.service.borrow_mut() = None;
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

fn apply(p: &Plan, sm: &FakeSm, sig: &FakeSig, dl: &FakeDl, tmp: &Path) -> services::Report {
    services::apply(
        p,
        Path::new("/apps/moneykeep-server"),
        sm,
        sig,
        dl,
        true,
        tmp,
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
    let r = services::apply(
        &plan(Some("TOKEN-A")),
        Path::new("/x"),
        &sm,
        &FakeSig(Ok(SIGNED.into())),
        &FakeDl::default(),
        false,
        tmp.path(),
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
