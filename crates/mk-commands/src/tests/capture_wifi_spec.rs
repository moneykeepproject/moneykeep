//! mobile-capture.md revision 10, tests 71, 72 and 74 (command side): Wi-Fi setup
//! through a fake computer and a fake capture server; nothing is installed and no
//! network is used.

use std::sync::Arc;

use super::*;
use crate::capture_setup::testing::{FakeCloudflare, FakeHost};
use crate::capture_setup::{LocalAddress, ServiceState};
use crate::capture_wifi::text;
use crate::connect::{Connector, MemorySecrets};

const NOW: i64 = 1_790_812_800;

struct T {
    b: Book,
    cf: FakeCloudflare,
    host: FakeHost,
}

fn wifi_book() -> T {
    let mut b = Book::new();
    b.standard();
    b.run("module.enable", json!({"module": "expenses"}));
    let cf = FakeCloudflare::new();
    let host = FakeHost::windows();
    host.with(|s| {
        s.addresses = vec![
            LocalAddress {
                address: "192.168.1.20".into(),
                adapter: "Wi-Fi".into(),
                mac: "a4:b1:c2:d3:e4:f5".into(),
                profile: "Private".into(),
                dhcp: true,
            },
            LocalAddress {
                address: "10.0.0.7".into(),
                adapter: "Ethernet".into(),
                mac: "00:11:22:33:44:55".into(),
                profile: "Public".into(),
                dhcp: false,
            },
            LocalAddress {
                address: "127.0.0.1".into(),
                adapter: "Loopback".into(),
                ..LocalAddress::default()
            },
        ];
    });
    b.r.set_connector(Connector {
        fetcher: Arc::new(cf.clone()),
        secrets: Box::new(MemorySecrets::new(true)),
        utc_offset_secs: 0,
        now: Some(NOW),
        host: Some(Arc::new(host.clone())),
    });
    T { b, cf, host }
}

fn apply(t: &mut T) -> Value {
    t.b.run(
        "capture.wifi_apply",
        json!({"address": "192.168.1.20", "pin": "246813"}),
    )
}

/// Test 71: addresses, PIN rules, firewall rule (Private and Domain only), QR
/// addresses, resume, Remove.
#[test]
fn at71_wifi_setup_commands() {
    let mut t = wifi_book();
    // The address list: home and office addresses with adapters, no loopback.
    let a = t.b.run("capture.wifi_addresses", json!({}));
    let list = a["addresses"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["adapter"], "Wi-Fi");
    assert_eq!(list[1]["profile"], "Public");
    assert!(a["why_fixed"].as_str().unwrap().contains("fixed address"));
    // PIN and address rules.
    for (args, what) in [
        (
            json!({"address": "192.168.1.20", "pin": "12345"}),
            "short PIN",
        ),
        (
            json!({"address": "192.168.1.20", "pin": "1234567890123"}),
            "long PIN",
        ),
        (
            json!({"address": "192.168.1.20", "pin": "12a456"}),
            "letters",
        ),
        (json!({"address": "192.168.1.20"}), "no PIN yet"),
        (
            json!({"address": "8.8.8.8", "pin": "246813"}),
            "internet address",
        ),
        (
            json!({"address": "192.168.1.20", "pin": "246813", "https_port": 80}),
            "low port",
        ),
    ] {
        let e = t.b.err("capture.wifi_apply", args);
        assert!(matches!(e, CommandError::InvalidArgs(_)), "{what}: {e}");
    }
    assert!(t.host.with(|s| s.wifi_installs.is_empty()).unwrap());
    let v = apply(&mut t);
    assert_eq!(v["pin_set"], true);
    assert_eq!(v["answered"], true);
    assert_eq!(v["cert_url"], "http://192.168.1.20:14080/");
    assert_eq!(v["app_url"], "https://192.168.1.20:14443/");
    // The firewall rule through the fake host: both ports, Private and Domain only.
    let req = t.host.with(|s| s.wifi_installs[0].clone()).unwrap();
    assert_eq!(req.firewall.name, "MoneyKeep capture (Wi-Fi)");
    assert_eq!(req.firewall.ports, vec![14443, 14080]);
    assert_eq!(
        req.firewall.profiles,
        vec!["Private".to_owned(), "Domain".to_owned()]
    );
    assert!(req.new_desktop_token, "no desktop connection yet");
    // The PIN went to the server only; the book keeps no copy.
    assert_eq!(
        t.cf.with(|s| s.pins.clone()).unwrap(),
        vec!["246813".to_owned()]
    );
    let s = t.b.run("capture.settings", json!({}));
    assert!(!s.to_string().contains("246813"));
    assert_eq!(s["configured"], true, "the desktop token was kept");
    let w = &s["wifi"];
    assert_eq!(w["installed"], true);
    assert_eq!(w["pin_set"], true);
    assert_eq!(w["firewall_rule"], "MoneyKeep capture (Wi-Fi)");
    assert_eq!(w["fingerprint"], "A1B2 C3D4 E5F6 0718 293A 4B5C 6D7E 8F90");
    assert_eq!(w["fingerprint"].as_str().unwrap().split(' ').count(), 8);
    // QR 2: the pairing address with the code.
    let p = t.b.run("capture.wifi_pair_code", json!({}));
    assert_eq!(p["pair_url"], "https://192.168.1.20:14443/#pair=ABCD2345");
    assert_eq!(p["cert_url"], "http://192.168.1.20:14080/");
    // Change PIN.
    t.b.run("capture.wifi_set_pin", json!({"pin": "13572468"}));
    assert_eq!(t.cf.with(|s| s.pins.len()).unwrap(), 2);
    assert!(
        t.b.try_run("capture.wifi_set_pin", json!({"pin": "1"}))
            .is_err()
    );
    // Resume: what was chosen is kept in the book (the dialog reopens there).
    let s = t.b.run("capture.settings", json!({}));
    assert_eq!(s["wifi"]["address"], "192.168.1.20");
    // Remove: the Wi-Fi phones, the firewall rule and the certificates go; a
    // Cloudflare phone stays.
    t.cf.with(|s| {
        s.devices = vec![
            json!({"id": "0123456789abcdef0123456789abcdef", "name": "Pixel", "paired_at": NOW, "via": "wifi"}),
            json!({"id": "fedcba9876543210fedcba9876543210", "name": "Away phone", "paired_at": NOW, "via": "cloudflare"}),
        ];
    });
    let r = t.b.run("capture.wifi_remove", json!({}));
    assert_eq!(r["phones"], 1);
    assert_eq!(r["phones_disconnected"], 1);
    let left = t.cf.with(|s| s.devices.clone()).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0]["via"], "cloudflare");
    t.host
        .with(|s| {
            assert!(s.firewall_rules.is_empty());
            assert!(!s.wifi_certs);
            assert_eq!(s.wifi_removes[0].firewall_rule, "MoneyKeep capture (Wi-Fi)");
            assert_eq!(
                s.report.server,
                ServiceState::Running,
                "kept for Cloudflare"
            );
        })
        .unwrap();
    let s = t.b.run("capture.settings", json!({}));
    assert_eq!(s["wifi"]["started"], false);
}

/// Test 72: Change address — the warning, a new certificate for the new address,
/// and the Wi-Fi phones not seen for a day.
#[test]
fn at72_change_address() {
    let mut t = wifi_book();
    apply(&mut t);
    t.cf.with(|s| {
        s.devices = vec![
            json!({"id": "0123456789abcdef0123456789abcdef", "name": "Old phone", "paired_at": NOW - 9 * 86_400, "last_seen": NOW - 2 * 86_400, "via": "wifi"}),
            json!({"id": "1123456789abcdef0123456789abcdef", "name": "Daily phone", "paired_at": NOW - 9 * 86_400, "last_seen": NOW - 3600, "via": "wifi"}),
            json!({"id": "2123456789abcdef0123456789abcdef", "name": "Away phone", "paired_at": NOW - 9 * 86_400, "via": "cloudflare"}),
        ];
    });
    let v = t.b.run(
        "capture.wifi_change_address",
        json!({"address": "192.168.1.31", "name": "moneykeep.home.arpa"}),
    );
    assert_eq!(v["warning"], text::CHANGE_WARNING);
    assert!(text::CHANGE_WARNING.starts_with(
        "Phones paired to the old address must send everything in their Outbox first."
    ));
    assert_eq!(v["stale_phones"], json!(["Old phone"]));
    assert_eq!(v["ca_created"], true);
    assert_eq!(v["host"], "moneykeep.home.arpa");
    let reqs = t.host.with(|s| s.wifi_installs.clone()).unwrap();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[1].address, "192.168.1.31");
    assert_eq!(reqs[1].name, "moneykeep.home.arpa");
    assert!(!reqs[1].new_desktop_token, "the desktop connection is kept");
    let s = t.b.run("capture.settings", json!({}));
    assert_eq!(s["wifi"]["address"], "192.168.1.31");
    assert_ne!(
        s["wifi"]["fingerprint"],
        "A1B2 C3D4 E5F6 0718 293A 4B5C 6D7E 8F90"
    );
    let p = t.b.run("capture.wifi_pair_code", json!({}));
    assert_eq!(
        p["pair_url"],
        "https://moneykeep.home.arpa:14443/#pair=ABCD2345"
    );
}

/// Test 74 (command side): both ways in at once; the devices list carries each
/// phone's way in; the light names a lost address.
#[test]
fn at74_both_ways_and_devices() {
    let mut t = wifi_book();
    apply(&mut t);
    t.cf.with(|s| {
        s.devices = vec![
            json!({"id": "0123456789abcdef0123456789abcdef", "name": "Pixel", "paired_at": NOW, "via": "wifi"}),
            json!({"id": "fedcba9876543210fedcba9876543210", "name": "iPhone", "paired_at": NOW, "via": "cloudflare"}),
        ];
        s.wifi = Some(json!({"enabled": true, "address": "192.168.1.20", "address_present": false}));
    });
    let d = t.b.run("capture.devices", json!({}));
    assert_eq!(d["devices"][0]["via"], "wifi");
    assert_eq!(d["devices"][1]["via"], "cloudflare");
    let st = t.b.run("capture.status", json!({}));
    assert_eq!(st["state"], "yellow");
    assert_eq!(st["text"], text::address_gone("192.168.1.20"));
    t.cf.with(|s| {
        s.wifi = Some(json!({"enabled": true, "address": "192.168.1.20", "address_present": true}));
    });
    let st = t.b.run("capture.status", json!({}));
    assert_eq!(st["state"], "green", "{st}");
}

#[test]
fn wifi_commands_are_not_offered_over_mcp() {
    for c in [
        "capture.wifi_apply",
        "capture.wifi_set_pin",
        "capture.wifi_pair_code",
        "capture.wifi_change_address",
        "capture.wifi_remove",
    ] {
        assert!(crate::NOT_OVER_MCP.contains(&c), "{c}");
    }
}
