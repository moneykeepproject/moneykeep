//! security-review-1 A1 in the app: after the capture server's data moved to its
//! protected folder, Settings → Phone capture's Status card offers "Remove the old
//! copy" (for 30 days), which removes it. Against the scripted Cloudflare API and
//! computer of `mk_commands::capture_setup::testing`: no network, nothing installed.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use crate::common::*;
use mk_commands::Session;
use mk_commands::capture_setup::OldCopy;
use mk_commands::capture_setup::testing::{FakeCloudflare, FakeHost, TEST_TOKEN};
use mk_commands::connect::{Connector, MemorySecrets};
use mk_ui::UserConfig;
use mk_ui::ctl::App;
use mk_views::testing::Role;
use serde_json::json;

type H = mk_views::testing::Harness;

const NOW: i64 = 1_790_812_800;
const OLD: &str = r"C:\Users\Pat\AppData\Local\MoneyKeep\data\capture-server";

fn shows(h: &H, part: &str) -> bool {
    labels_containing(h, "").iter().any(|l| l.contains(part))
}

fn wait_for(h: &mut H, part: &str, present: bool) {
    for _ in 0..400 {
        h.run_steps(2);
        if shows(h, part) == present {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    panic!(
        "{part:?} never {}: {:#?}",
        if present { "showed" } else { "went" },
        labels_containing(h, "")
    );
}

#[test]
fn sr_a1_remove_the_old_copy() {
    let dir = tempfile::tempdir().unwrap();
    let mut s =
        Session::create(&dir.path().join("p.moneykeep"), "Phone Books", "USD", "app").unwrap();
    let cf = FakeCloudflare::new();
    let host = FakeHost::windows();
    s.set_connector(Connector {
        fetcher: Arc::new(cf.clone()),
        secrets: Box::new(MemorySecrets::new(true)),
        utc_offset_secs: 0,
        now: Some(NOW),
        host: Some(Arc::new(host.clone())),
    });
    s.invoke("module.enable", json!({"module": "expenses"}))
        .unwrap();
    s.invoke("capture.setup_check_token", json!({"token": TEST_TOKEN}))
        .unwrap();
    s.invoke(
        "capture.setup_apply",
        json!({"emails": ["owner@example.com"]}),
    )
    .unwrap();
    host.with(|st| {
        st.report.old_copy = Some(OldCopy {
            path: OLD.into(),
            moved_at: NOW - 86_400,
        });
    });
    let app = App::new(
        Box::new(LocalBackend {
            session: Some(s),
            name: Some("Phone Books".into()),
        }),
        UserConfig::default(),
    );
    let mut h = harness(app);
    h.run();
    h.state_mut().open_view_spec("settings");
    h.run();
    h.get_by_role_and_label(Role::Tab, "Phone capture").click();
    h.run_steps(3);
    wait_for(&mut h, "A copy of it is still in your user folder", true);
    assert!(shows(&h, OLD));
    h.get_by_role_and_label(Role::Button, "Remove the old copy")
        .click();
    h.run_steps(3);
    wait_for(&mut h, "A copy of it is still in your user folder", false);
    assert!(host.with(|st| st.report.old_copy.is_none()).unwrap());
}
