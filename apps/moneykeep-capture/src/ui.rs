//! The phone screens (mobile-capture.md "WASM client"): Pair, Home (Take photo,
//! Choose photos, Enter expense, Outbox, Sent) and the expense form. Everything the
//! browser does (requests, IndexedDB, the file input and the canvas) sits behind
//! [`Platform`], so these screens build and run natively too.

use std::collections::HashMap;

use egui::{RichText, Ui};
use mc_capture_api::{
    self as api, ExpenseFields, ExpenseList, Lists, PairResponse, ReceiptCreated, Submission,
    SubmissionStatus, Tags, msg,
};

use crate::icons::{self, TileIcon};
use crate::outbox::{Action, Item, Outbox, Outcome, Photo, State, Storage};

/// A request to the page's own origin (`/api/v1/...`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: &'static str,
    pub path: String,
    pub body: Option<Vec<u8>>,
    pub content_type: Option<&'static str>,
    pub bearer: Option<String>,
}

/// An answer; status 0 means the network failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

/// A photo picked and prepared by the browser (scaled, re-encoded as JPEG).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedPhoto {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub thumb: Vec<u8>,
    pub thumb_w: u32,
    pub thumb_h: u32,
}

/// What the browser provides.
pub trait Platform {
    fn now_ms(&self) -> i64;
    /// Today's local date, `YYYY-MM-DD`.
    fn today(&self) -> String;
    fn online(&self) -> bool;
    fn default_device_name(&self) -> String;
    fn random16(&self) -> [u8; 16];
    /// Start a request; its answer comes from [`Platform::poll`] with this id.
    fn send(&mut self, req: Request) -> u64;
    fn poll(&mut self) -> Vec<(u64, Response)>;
    /// Open the camera (`capture="environment"`) or the photo picker (`multiple`).
    fn pick_photos(&mut self, camera: bool);
    fn poll_photos(&mut self) -> Vec<Result<PickedPhoto, String>>;
    fn storage(&mut self) -> &mut dyn Storage;
    /// The stored entries, once, after local storage has been read.
    fn loaded(&mut self) -> Option<Vec<(String, String)>>;
    /// The page address's fragment (`#pair=CODE` from the QR code shown by
    /// MoneyKeep), once; the browser removes it from the address. Fragments are
    /// never sent to the server.
    fn take_fragment(&mut self) -> Option<String> {
        None
    }
    /// Save `value` under `key` and report, through [`Platform::poll_saved`] with the
    /// returned id, once the write has completed (or failed). Used for the device
    /// token, so the paired screen is shown only once the pairing is stored.
    fn put_confirmed(&mut self, key: &str, value: &str) -> u64;
    fn poll_saved(&mut self) -> Vec<(u64, Result<(), String>)>;
    /// Ask the browser to keep this site's storage (`navigator.storage.persist()`).
    fn request_persistence(&mut self) {}
    /// Whether the browser promised to keep the storage, once known.
    fn persisted(&self) -> Option<bool> {
        None
    }
    /// Installation: running installed, the browser offers installing, iPhone/iPad.
    fn install(&self) -> Install {
        Install::default()
    }
    /// Show the browser's install prompt.
    fn prompt_install(&mut self) {}
    /// A small marker outside IndexedDB (`localStorage`) saying the app was paired on
    /// this browser before.
    fn paired_before(&self) -> bool {
        false
    }
    fn set_paired_before(&mut self) {}
    /// Reload the page (so Cloudflare Access shows its sign-in).
    fn reload(&mut self) {}
}

/// What the browser says about installing the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Install {
    /// Running as the installed app (`display-mode: standalone`).
    pub installed: bool,
    /// The browser offered installing (`beforeinstallprompt`).
    pub can_prompt: bool,
    /// iPhone or iPad (no install prompt; Share → Add to Home Screen).
    pub ios: bool,
}

const TOKEN_KEY: &str = "token";
/// Set when the server said this phone is no longer paired (revision 3).
const DISCONNECTED_KEY: &str = "disconnected";
const HINT_KEY: &str = "install_hint_dismissed";
const LISTS_KEY: &str = "lists";
const REFRESH_MS: i64 = 60_000;
const MAX_PHOTOS: usize = api::DEFAULT_MAX_RECEIPTS_PER_EXPENSE;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    Pair,
    Lists,
    Expenses,
    Outbox,
    DeleteSent(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Loading,
    Pair,
    Home,
    Form,
    /// The outbox list, opened from its tile (revision 5).
    Outbox,
    /// The sent list, opened from its tile.
    Sent,
}

#[derive(Debug, Clone, Default)]
struct Form {
    client_id: String,
    /// Editing a submission waiting on the server.
    server_id: Option<String>,
    date: String,
    merchant: String,
    amount: String,
    category: String,
    paid_with: String,
    purpose: String,
    class: String,
    location: String,
    fund: String,
    photos: Vec<Photo>,
    error: Option<String>,
}

/// The phone app.
pub struct CaptureApp<P: Platform> {
    pub p: P,
    screen: Screen,
    token: Option<String>,
    pub outbox: Outbox,
    lists: Lists,
    server: ExpenseList,
    pair_code: String,
    device_name: String,
    pair_error: Option<String>,
    form: Option<Form>,
    banner: Option<(bool, String)>,
    pending: Vec<(u64, Pending)>,
    action: Option<Action>,
    last_refresh_ms: i64,
    was_online: bool,
    thumbs: HashMap<String, egui::TextureHandle>,
    /// The device token being saved (write id, token).
    saving: Option<(u64, String)>,
    /// Cloudflare Access's session ended: show Sign in.
    signin: bool,
    /// Why the Pair screen shows, when known.
    pair_reason: Option<&'static str>,
    hint_dismissed: bool,
    about: bool,
}

impl<P: Platform> std::fmt::Debug for CaptureApp<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaptureApp")
            .field("screen", &self.screen)
            .field("outbox", &self.outbox.items.len())
            .finish_non_exhaustive()
    }
}

fn opt(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

fn server_message(r: &Response) -> String {
    serde_json::from_slice::<api::ApiError>(&r.body)
        .map(|e| e.error.message)
        .unwrap_or_else(|_| format!("The server answered {}.", r.status))
}

fn error_code(r: &Response) -> String {
    serde_json::from_slice::<api::ApiError>(&r.body)
        .map(|e| e.error.code)
        .unwrap_or_default()
}

/// Whether an answer is Cloudflare Access's sign-in instead of the API: a redirect
/// (the browser layer reports an opaque redirect as 302) or an HTML page.
pub fn is_access_login(r: &Response) -> bool {
    matches!(r.status, 301 | 302 | 303 | 307 | 308)
        || (r.status == 200
            && r.body
                .iter()
                .find(|b| !b.is_ascii_whitespace())
                .is_some_and(|b| *b == b'<'))
        || (r.status == 401 && error_code(r) == "not_signed_in")
}

/// How an answer to an outbox request is treated. Only `not_paired` ends the
/// pairing; everything else keeps the token.
pub fn classify(r: &Response) -> Result<Vec<u8>, Outcome> {
    if is_access_login(r) {
        return Err(Outcome::Retry {
            message: msg::SIGN_IN_AGAIN.into(),
        });
    }
    match r.status {
        200 | 201 => Ok(r.body.clone()),
        0 => Err(Outcome::Retry {
            message: "No connection — will send when online".into(),
        }),
        401 if error_code(r) == "not_paired" => Err(Outcome::Unpaired),
        401 => Err(Outcome::Retry {
            message: "Not signed in — reload the page to sign in again".into(),
        }),
        400 | 404 | 409 | 413 | 415 | 422 => Err(Outcome::Refused {
            message: server_message(r),
        }),
        _ => Err(Outcome::Retry {
            message: server_message(r),
        }),
    }
}

impl<P: Platform> CaptureApp<P> {
    pub fn new(p: P) -> Self {
        Self {
            p,
            screen: Screen::Loading,
            token: None,
            outbox: Outbox::default(),
            lists: Lists::default(),
            server: ExpenseList::default(),
            pair_code: String::new(),
            device_name: String::new(),
            pair_error: None,
            form: None,
            banner: None,
            pending: Vec::new(),
            action: None,
            last_refresh_ms: 0,
            was_online: true,
            thumbs: HashMap::new(),
            saving: None,
            signin: false,
            pair_reason: None,
            hint_dismissed: false,
            about: false,
        }
    }

    fn api(
        &mut self,
        method: &'static str,
        path: &str,
        body: Option<Vec<u8>>,
        ct: Option<&'static str>,
        what: Pending,
    ) {
        let id = self.p.send(Request {
            method,
            path: format!("{}{path}", api::API_PREFIX),
            body,
            content_type: ct,
            bearer: self.token.clone(),
        });
        self.pending.push((id, what));
    }

    fn refresh(&mut self) {
        if self.token.is_none() {
            return;
        }
        if !self.pending.iter().any(|(_, w)| *w == Pending::Lists) {
            self.api("GET", "/lists", None, None, Pending::Lists);
        }
        if !self.pending.iter().any(|(_, w)| *w == Pending::Expenses) {
            self.api("GET", "/expenses", None, None, Pending::Expenses);
        }
    }

    /// Everything that happens without a frame being drawn: loading, answers,
    /// sending the outbox and the timers.
    pub fn tick(&mut self) {
        let now = self.p.now_ms();
        if self.screen == Screen::Loading {
            if let Some(entries) = self.p.loaded() {
                self.outbox = Outbox::load(&entries);
                let mut disconnected = false;
                for (k, v) in &entries {
                    if k == TOKEN_KEY {
                        self.token = Some(v.clone());
                    } else if k == LISTS_KEY {
                        self.lists = serde_json::from_str(v).unwrap_or_default();
                    } else if k == DISCONNECTED_KEY {
                        disconnected = true;
                    } else if k == HINT_KEY {
                        self.hint_dismissed = true;
                    }
                }
                if self.token.is_none() {
                    self.pair_reason = if disconnected {
                        Some(msg::WAS_DISCONNECTED)
                    } else if self.p.paired_before() {
                        Some(msg::STORAGE_CLEARED)
                    } else {
                        None
                    };
                } else {
                    self.p.request_persistence();
                }
                self.device_name = self.p.default_device_name();
                // A pairing code from the QR code (mobile-capture.md revision 2 B7):
                // fill it in and pair at once — but only when not paired. A paired
                // phone that opens the QR address again (from the browser's history
                // or a shortcut) keeps its pairing (revision 3).
                let scanned = self
                    .p
                    .take_fragment()
                    .and_then(|f| api::code_from_fragment(&f));
                if let Some(code) = scanned {
                    if self.token.is_some() {
                        self.banner = Some((false, msg::ALREADY_PAIRED.into()));
                    } else {
                        self.pair_code = code;
                        self.send_pair();
                    }
                }
                self.screen = if self.token.is_some() {
                    Screen::Home
                } else {
                    Screen::Pair
                };
                self.refresh();
                self.last_refresh_ms = now;
            } else {
                return;
            }
        }
        for (id, resp) in self.p.poll() {
            let Some(pos) = self.pending.iter().position(|(p, _)| *p == id) else {
                continue;
            };
            let (_, what) = self.pending.remove(pos);
            self.answer(what, resp);
        }
        for (id, result) in self.p.poll_saved() {
            if self.saving.as_ref().is_some_and(|(w, _)| *w == id) {
                if let Some((_, token)) = self.saving.take() {
                    self.saved(token, result);
                }
            }
        }
        let online = self.p.online();
        if online && !self.was_online {
            // The `online` event: send right away.
            self.outbox.retry_now();
            self.refresh();
        }
        self.was_online = online;
        if now - self.last_refresh_ms >= REFRESH_MS {
            self.last_refresh_ms = now;
            self.outbox.retry_now();
            self.refresh();
        }
        if self.token.is_some() && self.action.is_none() {
            if let Some(a) = self.outbox.next_action(now, online) {
                self.send_action(&a);
                self.action = Some(a);
            }
        }
        for r in self.p.poll_photos() {
            match r {
                Ok(ph) => self.add_photo(ph),
                Err(m) => self.banner = Some((true, m)),
            }
        }
    }

    fn send_action(&mut self, a: &Action) {
        match a {
            Action::Upload { jpeg, .. } => self.api(
                "POST",
                "/receipts",
                Some(jpeg.clone()),
                Some("image/jpeg"),
                Pending::Outbox,
            ),
            Action::Submit { body, .. } => {
                let b = serde_json::to_vec(body).unwrap_or_default();
                self.api(
                    "POST",
                    "/expenses",
                    Some(b),
                    Some("application/json"),
                    Pending::Outbox,
                )
            }
            Action::Patch {
                server_id, body, ..
            } => {
                let b = serde_json::to_vec(body).unwrap_or_default();
                self.api(
                    "PATCH",
                    &format!("/expenses/{server_id}"),
                    Some(b),
                    Some("application/json"),
                    Pending::Outbox,
                )
            }
        }
    }

    fn answer(&mut self, what: Pending, r: Response) {
        let now = self.p.now_ms();
        match what {
            Pending::Pair => {
                if r.status == 201 {
                    match serde_json::from_slice::<PairResponse>(&r.body) {
                        Ok(p) => {
                            // The paired screen shows once the token is stored.
                            let id = self.p.put_confirmed(TOKEN_KEY, &p.device_token);
                            self.saving = Some((id, p.device_token));
                            self.pair_code.clear();
                            self.pair_error = None;
                        }
                        Err(_) => self.pair_error = Some("The answer was not understood.".into()),
                    }
                } else if is_access_login(&r) {
                    self.signin = true;
                    self.pair_error = Some(msg::SIGN_IN_AGAIN.into());
                } else if r.status == 0 {
                    self.pair_error = Some("No connection. Try again when online.".into());
                } else {
                    self.pair_error = Some(server_message(&r));
                }
            }
            Pending::Lists => {
                if r.status == 200 && !is_access_login(&r) {
                    if let Ok(l) = serde_json::from_slice::<Lists>(&r.body) {
                        if let Ok(json) = serde_json::to_string(&l) {
                            self.p.storage().put(LISTS_KEY, &json);
                        }
                        self.lists = l;
                    }
                } else {
                    self.note_failure(&r);
                }
            }
            Pending::Expenses => {
                if r.status == 200 && !is_access_login(&r) {
                    if let Ok(l) = serde_json::from_slice::<ExpenseList>(&r.body) {
                        self.server = l;
                    }
                } else {
                    self.note_failure(&r);
                }
            }
            Pending::DeleteSent(id) => {
                if r.status == 200 {
                    let store = self.p.storage();
                    self.outbox.forget_sent(&id, store);
                    self.refresh();
                } else {
                    self.banner = Some((true, server_message(&r)));
                }
            }
            Pending::Outbox => {
                let Some(a) = self.action.take() else { return };
                let outcome = match classify(&r) {
                    Ok(body) => match &a {
                        Action::Upload { .. } => serde_json::from_slice::<ReceiptCreated>(&body)
                            .map(|c| Outcome::Uploaded {
                                receipt_id: c.receipt_id,
                            })
                            .unwrap_or(Outcome::Retry {
                                message: "The answer was not understood.".into(),
                            }),
                        Action::Submit { .. } | Action::Patch { .. } => {
                            serde_json::from_slice::<Submission>(&body)
                                .map(|s| Outcome::Submitted { server_id: s.id })
                                .unwrap_or(Outcome::Retry {
                                    message: "The answer was not understood.".into(),
                                })
                        }
                    },
                    Err(o) => o,
                };
                let sent = matches!(outcome, Outcome::Submitted { .. });
                let unpaired = outcome == Outcome::Unpaired;
                if matches!(&outcome, Outcome::Retry { message } if message == msg::SIGN_IN_AGAIN) {
                    self.signin = true;
                }
                let store = self.p.storage();
                self.outbox.complete(&a, outcome, now, store);
                if unpaired {
                    self.forget_pairing();
                }
                if sent {
                    self.refresh();
                }
            }
        }
    }

    /// The token write finished.
    fn saved(&mut self, token: String, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.token = Some(token);
                self.p.storage().delete(DISCONNECTED_KEY);
                self.p.set_paired_before();
                self.p.request_persistence();
                self.pair_reason = None;
                self.outbox.paired();
                self.banner = None;
                self.signin = false;
                self.screen = Screen::Home;
                self.refresh();
            }
            Err(_) => self.pair_error = Some(msg::PAIRING_NOT_SAVED.into()),
        }
    }

    /// The server said this phone is no longer paired: the only answer that ends the
    /// pairing (besides Sign out). The outbox stays on the phone.
    fn forget_pairing(&mut self) {
        self.p.storage().delete(TOKEN_KEY);
        self.p.storage().put(DISCONNECTED_KEY, "1");
        self.token = None;
        self.outbox.unpaired = true;
        self.pair_reason = Some(msg::WAS_DISCONNECTED);
        self.banner = Some((true, msg::DISCONNECTED.into()));
        if self.screen != Screen::Form {
            self.screen = Screen::Pair;
        }
    }

    fn note_failure(&mut self, r: &Response) {
        if r.status == 401 && error_code(r) == "not_paired" {
            self.forget_pairing();
        } else if is_access_login(r) {
            self.signin = true;
        }
    }

    fn add_photo(&mut self, ph: PickedPhoto) {
        let form = match &mut self.form {
            Some(f) => f,
            None => return,
        };
        if form.photos.len() >= MAX_PHOTOS {
            form.error = Some(format!("An expense can have at most {MAX_PHOTOS} photos."));
            return;
        }
        form.photos.push(Photo {
            jpeg: ph.jpeg,
            width: ph.width,
            height: ph.height,
            thumb: ph.thumb,
            thumb_w: ph.thumb_w,
            thumb_h: ph.thumb_h,
            receipt_id: None,
        });
    }

    fn new_form(&mut self) -> Form {
        Form {
            client_id: crate::outbox::uuid_from(self.p.random16()),
            date: self.p.today(),
            ..Form::default()
        }
    }

    fn form_from_item(i: &Item) -> Form {
        let f = &i.fields;
        let s = |v: &Option<String>| v.clone().unwrap_or_default();
        Form {
            client_id: i.client_id.clone(),
            server_id: i.server_id.clone(),
            date: s(&f.date),
            merchant: s(&f.merchant),
            amount: s(&f.amount),
            category: s(&f.category),
            paid_with: s(&f.paid_with),
            purpose: s(&f.purpose),
            class: s(&f.tags.class),
            location: s(&f.tags.location),
            fund: s(&f.tags.fund),
            photos: i.photos.clone(),
            error: None,
        }
    }

    fn form_from_submission(&mut self, sub: &Submission) -> Form {
        let f = &sub.fields;
        let s = |v: &Option<String>| v.clone().unwrap_or_default();
        Form {
            client_id: crate::outbox::uuid_from(self.p.random16()),
            server_id: Some(sub.id.clone()),
            date: s(&f.date),
            merchant: s(&f.merchant),
            amount: s(&f.amount),
            category: s(&f.category),
            paid_with: s(&f.paid_with),
            purpose: s(&f.purpose),
            class: s(&f.tags.class),
            location: s(&f.tags.location),
            fund: s(&f.tags.fund),
            // Photos already on the server are kept by id.
            photos: sub
                .receipt_ids
                .iter()
                .map(|r| Photo {
                    jpeg: Vec::new(),
                    width: 0,
                    height: 0,
                    thumb: Vec::new(),
                    thumb_w: 0,
                    thumb_h: 0,
                    receipt_id: Some(r.clone()),
                })
                .collect(),
            error: None,
        }
    }

    fn fields_of(f: &Form) -> ExpenseFields {
        ExpenseFields {
            date: opt(&f.date),
            merchant: opt(&f.merchant),
            amount: opt(&f.amount).map(|a| a.replace(',', ".")),
            category: opt(&f.category),
            paid_with: opt(&f.paid_with),
            purpose: opt(&f.purpose),
            tags: Tags {
                class: opt(&f.class),
                location: opt(&f.location),
                fund: opt(&f.fund),
            },
        }
    }

    /// Save the form to the outbox (`send`: queued; else a draft).
    fn save_form(&mut self, send: bool) {
        let Some(mut f) = self.form.take() else {
            return;
        };
        let fields = Self::fields_of(&f);
        if send {
            let today = api::parse_date(&self.p.today()).unwrap_or(0);
            if let Err(errors) = api::validate_expense(
                &fields,
                &f.photos
                    .iter()
                    .map(|p| p.receipt_id.clone().unwrap_or_else(|| "0".repeat(32)))
                    .collect::<Vec<_>>(),
                today,
                MAX_PHOTOS,
            ) {
                f.error = Some(
                    errors
                        .into_iter()
                        .map(|e| e.message)
                        .collect::<Vec<_>>()
                        .join(" "),
                );
                self.form = Some(f);
                return;
            }
        }
        let item = Item {
            client_id: f.client_id.clone(),
            fields,
            photos: f.photos,
            state: if send { State::Queued } else { State::Draft },
            server_id: f.server_id,
            attempts: 0,
            next_try_ms: 0,
            last_error: None,
            created_ms: self.p.now_ms(),
        };
        let store = self.p.storage();
        self.outbox.put(item, store);
        self.screen = Screen::Home;
    }

    fn thumb(&mut self, ctx: &egui::Context, key: &str, p: &Photo) -> Option<egui::TextureHandle> {
        if p.thumb.is_empty() || p.thumb_w == 0 || p.thumb_h == 0 {
            return None;
        }
        if let Some(t) = self.thumbs.get(key) {
            return Some(t.clone());
        }
        let size = [
            usize::try_from(p.thumb_w).ok()?,
            usize::try_from(p.thumb_h).ok()?,
        ];
        if size[0].saturating_mul(size[1]).saturating_mul(4) != p.thumb.len() {
            return None;
        }
        let img = egui::ColorImage::from_rgba_unmultiplied(size, &p.thumb);
        let t = ctx.load_texture(key, img, egui::TextureOptions::LINEAR);
        self.thumbs.insert(key.to_owned(), t.clone());
        Some(t)
    }

    /// Draw a frame.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.tick();
        {
            let s = ui.spacing_mut();
            // Tap targets of at least 44 px.
            s.interact_size.y = 44.0;
            s.button_padding = egui::vec2(14.0, 10.0);
            s.item_spacing = egui::vec2(8.0, 10.0);
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(560.0));
                if let Some((err, m)) = self.banner.clone() {
                    ui.horizontal_wrapped(|ui| {
                        let t = RichText::new(&m);
                        ui.label(if err {
                            t.color(ui.visuals().error_fg_color)
                        } else {
                            t
                        });
                        if ui.small_button("×").on_hover_text("Dismiss").clicked() {
                            self.banner = None;
                        }
                    });
                }
                if self.signin {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(msg::SIGN_IN_AGAIN).strong());
                        if ui.button("Sign in").clicked() {
                            self.p.reload();
                        }
                    });
                }
                match self.screen {
                    Screen::Loading => {
                        ui.label("Loading…");
                    }
                    Screen::Pair => self.pair_screen(ui),
                    Screen::Home => self.home(ui),
                    Screen::Form => self.form_screen(ui),
                    Screen::Outbox => self.outbox_screen(ui),
                    Screen::Sent => self.sent_screen(ui),
                }
            });
        let busy = !self.pending.is_empty() || self.action.is_some();
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(if busy {
                100
            } else {
                1000
            }));
    }

    fn pair_screen(&mut self, ui: &mut Ui) {
        ui.heading("MoneyKeep capture");
        if let Some(reason) = self.pair_reason {
            ui.label(RichText::new(reason).strong());
        }
        let install = self.p.install();
        if install.ios && !install.installed {
            ui.label(msg::IOS_INSTALL_FIRST);
        }
        if self.saving.is_some() {
            ui.label("Saving the pairing…");
            return;
        }
        ui.label("Enter the code shown in MoneyKeep on your computer");
        ui.add(
            egui::TextEdit::singleline(&mut self.pair_code)
                .hint_text("8-character code")
                .char_limit(12)
                .font(egui::TextStyle::Heading),
        );
        ui.label("Name for this phone");
        ui.add(egui::TextEdit::singleline(&mut self.device_name).char_limit(api::MAX_DEVICE_NAME));
        let waiting = self.pending.iter().any(|(_, w)| *w == Pending::Pair);
        if ui
            .add_enabled(!waiting, egui::Button::new(RichText::new("Pair").strong()))
            .clicked()
        {
            self.send_pair();
        }
        if let Some(e) = &self.pair_error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    }

    /// The Install hint, once, until dismissed (revision 3).
    fn install_hint(&mut self, ui: &mut Ui) {
        let install = self.p.install();
        if install.installed || self.hint_dismissed || !(install.can_prompt || install.ios) {
            return;
        }
        ui.group(|ui| {
            if install.can_prompt {
                ui.label("Install MoneyKeep capture on this phone so it opens like an app and keeps its pairing.");
                if ui.button(RichText::new("Install app").strong()).clicked() {
                    self.p.prompt_install();
                    self.dismiss_hint();
                }
            } else {
                ui.label(msg::IOS_INSTALL);
            }
            if ui.small_button("Not now").clicked() {
                self.dismiss_hint();
            }
        });
    }

    fn dismiss_hint(&mut self) {
        self.hint_dismissed = true;
        self.p.storage().put(HINT_KEY, "1");
    }

    /// `POST /pair` with the code and the phone's name.
    fn send_pair(&mut self) {
        let body = serde_json::to_vec(&api::PairRequest {
            code: api::normalize_code(&self.pair_code),
            device_name: self.device_name.clone(),
        })
        .unwrap_or_default();
        self.pair_error = None;
        self.api(
            "POST",
            "/pair",
            Some(body),
            Some("application/json"),
            Pending::Pair,
        );
    }

    fn home(&mut self, ui: &mut Ui) {
        // The menu button first, at the left of the title (revision 4).
        ui.horizontal(|ui| {
            let menu = menu_button(ui);
            egui::Popup::menu(&menu).show(|ui| {
                if ui.button("Refresh").clicked() {
                    self.outbox.retry_now();
                    self.refresh();
                }
                if ui.button("About this phone").clicked() {
                    self.about = !self.about;
                }
                if ui.button("Sign out").clicked() {
                    self.p.storage().delete(TOKEN_KEY);
                    self.token = None;
                    self.pair_reason = None;
                    self.screen = Screen::Pair;
                }
            });
            ui.heading("MoneyKeep capture");
        });
        if self.about {
            ui.group(|ui| {
                ui.label(RichText::new("About this phone").strong());
                ui.label(match self.p.persisted() {
                    Some(true) => msg::STORAGE_KEPT,
                    Some(false) => msg::STORAGE_MAY_CLEAR,
                    None => "Storage: checking…",
                });
                let installed = self.p.install().installed;
                ui.label(if installed {
                    "Running as the installed app"
                } else {
                    "Running in the browser"
                });
            });
        }
        self.install_hint(ui);
        if !self.lists.book_name.is_empty() {
            ui.label(RichText::new(&self.lists.book_name).weak());
        }
        // The actions as tiles (revision 5): 2 per row on phones, 3 when wider.
        let waiting = self.outbox.items.len();
        let outbox_name = if waiting == 0 {
            "Outbox".to_owned()
        } else {
            format!("Outbox, {waiting} waiting")
        };
        let tiles = [
            (
                TileIcon::Camera,
                "Take photo",
                "Take photo".to_owned(),
                true,
            ),
            (
                TileIcon::Gallery,
                "Choose photos",
                "Choose photos".to_owned(),
                true,
            ),
            (
                TileIcon::ReceiptPencil,
                "Enter expense",
                "Enter expense".to_owned(),
                true,
            ),
            (TileIcon::Outbox, "Outbox", outbox_name, false),
            (TileIcon::Sent, "Sent", "Sent".to_owned(), false),
        ];
        let mut tapped = None;
        let (cols, side) = tile_layout(ui.available_width());
        let gap = 12.0;
        egui::Grid::new("home-tiles")
            .spacing(egui::vec2(gap, gap))
            .show(ui, |ui| {
                for (i, (icon, label, name, accent)) in tiles.iter().enumerate() {
                    let badge = (*icon == TileIcon::Outbox && waiting > 0).then_some(waiting);
                    if tile(ui, side, *icon, label, name, *accent, badge).clicked() {
                        tapped = Some(i);
                    }
                    if (i + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });
        match tapped {
            Some(0) => {
                let f = self.new_form();
                self.form = Some(f);
                self.screen = Screen::Form;
                self.p.pick_photos(true);
            }
            Some(1) => {
                let f = self.new_form();
                self.form = Some(f);
                self.screen = Screen::Form;
                self.p.pick_photos(false);
            }
            Some(2) => {
                let f = self.new_form();
                self.form = Some(f);
                self.screen = Screen::Form;
            }
            Some(3) => self.screen = Screen::Outbox,
            Some(4) => self.screen = Screen::Sent,
            _ => {}
        }
    }

    /// A list screen's title row: Back (to the tiles) and the heading.
    fn list_header(&mut self, ui: &mut Ui, title: &str) {
        ui.horizontal(|ui| {
            if ui.button("Back").clicked() {
                self.screen = Screen::Home;
            }
            ui.heading(title);
        });
    }

    fn outbox_screen(&mut self, ui: &mut Ui) {
        self.list_header(ui, "Outbox");
        if self.outbox.items.is_empty() {
            ui.label(RichText::new("Nothing waiting to send.").weak());
        }
        let now = self.p.now_ms();
        let online = self.p.online();
        let mut edit: Option<Form> = None;
        let mut delete: Option<String> = None;
        for i in &self.outbox.items {
            ui.group(|ui| {
                ui.label(RichText::new(summary(&i.fields, i.photos.len())).strong());
                let status = match i.state {
                    State::Draft => "Saved for later".to_owned(),
                    State::NeedsAttention => i
                        .last_error
                        .clone()
                        .unwrap_or_else(|| "Needs attention".into()),
                    State::Queued if self.outbox.unpaired => msg::DISCONNECTED.to_owned(),
                    State::Queued if !online => "Waiting for a connection".to_owned(),
                    State::Queued if i.next_try_ms > now => format!(
                        "{} — trying again in {} s",
                        i.last_error.clone().unwrap_or_else(|| "Not sent".into()),
                        (i.next_try_ms - now) / 1000 + 1
                    ),
                    State::Queued => "Sending…".to_owned(),
                };
                ui.label(status);
                ui.horizontal(|ui| {
                    if ui.button("Edit").clicked() {
                        edit = Some(Self::form_from_item(i));
                    }
                    if ui.button("Delete").clicked() {
                        delete = Some(i.client_id.clone());
                    }
                });
            });
        }
        if let Some(f) = edit {
            self.form = Some(f);
            self.screen = Screen::Form;
        }
        if let Some(c) = delete {
            let store = self.p.storage();
            self.outbox.remove(&c, store);
        }
    }

    fn sent_screen(&mut self, ui: &mut Ui) {
        self.list_header(ui, "Sent");
        let waiting = self.server.waiting.clone();
        let collected = self.server.collected.clone();
        if waiting.is_empty() && collected.is_empty() {
            ui.label(RichText::new("Nothing sent yet.").weak());
        }
        let mut edit_sub: Option<Submission> = None;
        let mut del_sub: Option<String> = None;
        for s in waiting.iter().chain(collected.iter()) {
            let local = self.outbox.sent.iter().find(|x| x.client_id == s.client_id);
            let fields = if s.fields.is_empty() {
                local.map(|l| l.fields.clone()).unwrap_or_default()
            } else {
                s.fields.clone()
            };
            ui.group(|ui| {
                ui.label(RichText::new(summary(&fields, s.receipt_ids.len())).strong());
                match s.status {
                    SubmissionStatus::Waiting => {
                        ui.label("Waiting for your computer");
                        ui.horizontal(|ui| {
                            if ui.button("Edit").clicked() {
                                edit_sub = Some(s.clone());
                            }
                            if ui.button("Delete").clicked() {
                                del_sub = Some(s.id.clone());
                            }
                        });
                    }
                    SubmissionStatus::Collected => {
                        let day = s
                            .collected_at
                            .map(|t| api::format_date(t.div_euclid(86_400)))
                            .unwrap_or_default();
                        ui.label(format!("Collected on {day}"));
                    }
                }
            });
        }
        if let Some(s) = edit_sub {
            let f = self.form_from_submission(&s);
            self.form = Some(f);
            self.screen = Screen::Form;
        }
        if let Some(id) = del_sub {
            self.api(
                "DELETE",
                &format!("/expenses/{id}"),
                None,
                None,
                Pending::DeleteSent(id.clone()),
            );
        }
    }

    fn form_screen(&mut self, ui: &mut Ui) {
        let Some(mut f) = self.form.take() else {
            self.screen = Screen::Home;
            return;
        };
        ui.heading(if f.server_id.is_some() {
            "Change expense"
        } else {
            "Expense"
        });
        // Photo strip.
        let mut remove: Option<usize> = None;
        let photos = f.photos.clone();
        ui.horizontal_wrapped(|ui| {
            for (n, p) in photos.iter().enumerate() {
                let key = format!("{}:{n}", f.client_id);
                ui.vertical(|ui| {
                    match self.thumb(ui.ctx(), &key, p) {
                        Some(t) => {
                            ui.add(egui::Image::new(&t).max_size(egui::vec2(96.0, 96.0)));
                        }
                        None => {
                            ui.label(format!("Photo {}", n + 1));
                        }
                    }
                    if ui.small_button("Remove").clicked() {
                        remove = Some(n);
                    }
                });
            }
            if f.photos.len() < MAX_PHOTOS {
                if ui.button("Add photo").clicked() {
                    self.p.pick_photos(true);
                }
                if ui.button("Choose").clicked() {
                    self.p.pick_photos(false);
                }
            }
        });
        if let Some(n) = remove {
            if n < f.photos.len() {
                f.photos.remove(n);
                self.thumbs.retain(|k, _| !k.starts_with(&f.client_id));
            }
        }
        let full = ui.available_width();
        ui.label("Date");
        ui.add(
            egui::TextEdit::singleline(&mut f.date)
                .hint_text("YYYY-MM-DD")
                .desired_width(full),
        );
        ui.label("Merchant");
        ui.add(
            egui::TextEdit::singleline(&mut f.merchant)
                .char_limit(api::MAX_MERCHANT)
                .desired_width(full),
        );
        let typed = f.merchant.trim().to_lowercase();
        if !typed.is_empty() {
            let hits: Vec<String> = self
                .lists
                .merchants
                .iter()
                .filter(|m| m.to_lowercase().starts_with(&typed) && m.to_lowercase() != typed)
                .take(4)
                .cloned()
                .collect();
            ui.horizontal_wrapped(|ui| {
                for m in hits {
                    if ui.button(&m).clicked() {
                        f.merchant = m;
                    }
                }
            });
        }
        ui.label("Amount");
        ui.add(
            egui::TextEdit::singleline(&mut f.amount)
                .hint_text("0.00")
                .desired_width(full),
        );
        pick(ui, "Category", &mut f.category, &self.lists.categories);
        pick(ui, "Paid with", &mut f.paid_with, &self.lists.paid_with);
        ui.label("Purpose (optional)");
        ui.add(
            egui::TextEdit::multiline(&mut f.purpose)
                .desired_rows(2)
                .desired_width(full),
        );
        let tags = self.lists.tags.clone();
        if !tags.class.is_empty() {
            pick(ui, "Class", &mut f.class, &tags.class);
        }
        if !tags.location.is_empty() {
            pick(ui, "Location", &mut f.location, &tags.location);
        }
        if !tags.fund.is_empty() {
            pick(ui, "Fund", &mut f.fund, &tags.fund);
        }
        if let Some(e) = &f.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        let mut action = 0;
        ui.horizontal(|ui| {
            if ui
                .add(egui::Button::new(RichText::new("Send").strong()))
                .clicked()
            {
                action = 1;
            }
            if ui.button("Save for later").clicked() {
                action = 2;
            }
            if ui.button("Cancel").clicked() {
                action = 3;
            }
        });
        self.form = Some(f);
        match action {
            1 => self.save_form(true),
            2 => self.save_form(false),
            3 => {
                self.form = None;
                self.screen = Screen::Home;
            }
            _ => {}
        }
    }
}

/// "2026-10-23 · Office Depot · 45.20 · 1 photo".
/// The tile grid for a screen `width` wide: (columns, tile side in px).
#[allow(clippy::float_arithmetic)]
fn tile_layout(width: f32) -> (usize, f32) {
    let cols: usize = if width >= 480.0 { 3 } else { 2 };
    let n = if cols == 3 { 3.0 } else { 2.0 };
    let side = ((width - 12.0 * (n - 1.0)) / n).clamp(120.0, 160.0);
    (cols, side)
}

/// The capture actions' accent colour (white text on it has a contrast above 4.5).
const ACCENT: egui::Color32 = egui::Color32::from_rgb(0x1f, 0x5f, 0xbf);

/// A home-screen tile: a rounded square with a large painted icon above `label`,
/// accent-coloured for the capture actions, neutral otherwise, darker while pressed;
/// a count badge at the top right when `badge` is set. Accessible name `name`.
#[allow(clippy::float_arithmetic)]
fn tile(
    ui: &mut Ui,
    side: f32,
    icon: TileIcon,
    label: &str,
    name: &str,
    accent: bool,
    badge: Option<usize>,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let v = ui.visuals();
    let (mut fill, fg) = if accent {
        (ACCENT, egui::Color32::WHITE)
    } else {
        (v.widgets.inactive.weak_bg_fill, v.text_color())
    };
    let darker = |c: egui::Color32, by: u8| {
        egui::Color32::from_rgb(
            c.r().saturating_sub(by),
            c.g().saturating_sub(by),
            c.b().saturating_sub(by),
        )
    };
    if resp.is_pointer_button_down_on() {
        fill = darker(fill, 40);
    } else if resp.hovered() {
        fill = darker(fill, 14);
    }
    let painter = ui.painter();
    painter.rect_filled(rect, 16.0, fill);
    if !accent {
        painter.rect_stroke(
            rect,
            16.0,
            v.widgets.inactive.bg_stroke,
            egui::StrokeKind::Inside,
        );
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            18.0,
            v.selection.stroke,
            egui::StrokeKind::Outside,
        );
    }
    let icon_side = side * 0.42;
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.top() + side * 0.4),
        egui::vec2(icon_side, icon_side),
    );
    icons::paint(painter, icon_rect, icon, fg);
    painter.text(
        egui::pos2(rect.center().x, rect.top() + side * 0.8),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(17.0),
        fg,
    );
    if let Some(n) = badge {
        let c = egui::pos2(rect.right() - 20.0, rect.top() + 20.0);
        painter.circle_filled(c, 13.0, egui::Color32::from_rgb(0xc0, 0x26, 0x26));
        painter.text(
            c,
            egui::Align2::CENTER_CENTER,
            n.to_string(),
            egui::FontId::proportional(14.0),
            egui::Color32::WHITE,
        );
    }
    resp
}

/// The menu button: three painted lines (no font glyph), a 44 px tap target,
/// accessible name "Menu".
// Pixel positions of the three lines (drawing only, no money).
#[allow(clippy::float_arithmetic)]
fn menu_button(ui: &mut Ui) -> egui::Response {
    let side = 44.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Menu"));
    let visuals = ui.style().interact(&resp);
    let painter = ui.painter();
    if resp.hovered() || resp.has_focus() {
        painter.rect_filled(rect, 6, visuals.bg_fill);
    }
    let stroke = egui::Stroke::new(2.5, visuals.fg_stroke.color);
    let (x0, x1) = (rect.left() + 12.0, rect.right() - 12.0);
    for dy in [-7.0_f32, 0.0, 7.0] {
        let y = rect.center().y + dy;
        painter.line_segment([egui::pos2(x0, y), egui::pos2(x1, y)], stroke);
    }
    resp
}

fn summary(f: &ExpenseFields, photos: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    for v in [&f.date, &f.merchant, &f.amount].into_iter().flatten() {
        parts.push(v.clone());
    }
    if photos > 0 {
        parts.push(format!(
            "{photos} photo{}",
            if photos == 1 { "" } else { "s" }
        ));
    }
    if parts.is_empty() {
        "Expense".into()
    } else {
        parts.join(" · ")
    }
}

/// A picker from a published list (free text when nothing was published yet).
fn pick(ui: &mut Ui, label: &str, value: &mut String, choices: &[String]) {
    ui.label(format!("{label} (optional)"));
    if choices.is_empty() {
        ui.add(egui::TextEdit::singleline(value).desired_width(ui.available_width()));
        return;
    }
    let shown = if value.is_empty() {
        "None".to_owned()
    } else {
        value.clone()
    };
    egui::ComboBox::from_id_salt(label)
        .selected_text(shown)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            if ui.selectable_label(value.is_empty(), "None").clicked() {
                value.clear();
            }
            for c in choices {
                if ui.selectable_label(value == c, c).clicked() {
                    value.clone_from(c);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use std::collections::BTreeMap;

    use super::*;

    #[derive(Default)]
    struct Mem(BTreeMap<String, String>);

    impl Storage for Mem {
        fn put(&mut self, key: &str, value: &str) {
            self.0.insert(key.into(), value.into());
        }
        fn delete(&mut self, key: &str) {
            self.0.remove(key);
        }
    }

    /// A scripted browser: answers come from `replies` by path.
    #[derive(Default)]
    struct Fake {
        now: i64,
        online: bool,
        store: Mem,
        loaded: Option<Vec<(String, String)>>,
        fragment: Option<String>,
        /// Token writes fail (private browsing).
        fail_writes: bool,
        saved: Vec<(u64, Result<(), String>)>,
        persist_asked: usize,
        marker: bool,
        install: Install,
        reloads: usize,
        sent: Vec<(u64, Request)>,
        answers: Vec<(u64, Response)>,
        next: u64,
    }

    impl Platform for Fake {
        fn now_ms(&self) -> i64 {
            self.now
        }
        fn today(&self) -> String {
            "2026-10-23".into()
        }
        fn online(&self) -> bool {
            self.online
        }
        fn default_device_name(&self) -> String {
            "Test phone".into()
        }
        fn random16(&self) -> [u8; 16] {
            [3; 16]
        }
        fn send(&mut self, req: Request) -> u64 {
            self.next += 1;
            self.sent.push((self.next, req));
            self.next
        }
        fn poll(&mut self) -> Vec<(u64, Response)> {
            std::mem::take(&mut self.answers)
        }
        fn pick_photos(&mut self, _camera: bool) {}
        fn poll_photos(&mut self) -> Vec<Result<PickedPhoto, String>> {
            Vec::new()
        }
        fn storage(&mut self) -> &mut dyn Storage {
            &mut self.store
        }
        fn loaded(&mut self) -> Option<Vec<(String, String)>> {
            self.loaded.take()
        }
        fn take_fragment(&mut self) -> Option<String> {
            self.fragment.take()
        }
        fn put_confirmed(&mut self, key: &str, value: &str) -> u64 {
            self.next += 1;
            if self.fail_writes {
                self.saved
                    .push((self.next, Err("QuotaExceededError".into())));
            } else {
                self.store.put(key, value);
                self.saved.push((self.next, Ok(())));
            }
            self.next
        }
        fn poll_saved(&mut self) -> Vec<(u64, Result<(), String>)> {
            std::mem::take(&mut self.saved)
        }
        fn request_persistence(&mut self) {
            self.persist_asked += 1;
        }
        fn persisted(&self) -> Option<bool> {
            Some(true)
        }
        fn install(&self) -> Install {
            self.install
        }
        fn paired_before(&self) -> bool {
            self.marker
        }
        fn set_paired_before(&mut self) {
            self.marker = true;
        }
        fn reload(&mut self) {
            self.reloads += 1;
        }
    }

    fn reply(app: &mut CaptureApp<Fake>, id: u64, status: u16, body: &str) {
        app.p.answers.push((
            id,
            Response {
                status,
                body: body.as_bytes().to_vec(),
            },
        ));
    }

    /// The screens drive the outbox: a queued item is sent once paired, a revoked
    /// phone keeps its outbox and says so.
    #[test]
    fn pairing_sending_and_disconnect() {
        let mut app = CaptureApp::new(Fake {
            online: true,
            loaded: Some(Vec::new()),
            ..Fake::default()
        });
        app.tick();
        assert_eq!(app.screen, Screen::Pair);
        app.pair_code = "abcd efgh".into();
        let body = serde_json::to_vec(&api::PairRequest {
            code: api::normalize_code(&app.pair_code),
            device_name: app.device_name.clone(),
        })
        .unwrap();
        app.api(
            "POST",
            "/pair",
            Some(body),
            Some("application/json"),
            Pending::Pair,
        );
        let (id, req) = app.p.sent.last().cloned().unwrap();
        assert_eq!(req.path, "/api/v1/pair");
        assert!(String::from_utf8_lossy(req.body.as_deref().unwrap()).contains("ABCDEFGH"));
        reply(
            &mut app,
            id,
            201,
            &format!(r#"{{"device_id":"d","device_token":"{}"}}"#, "t".repeat(43)),
        );
        app.tick();
        assert_eq!(app.screen, Screen::Home);
        assert_eq!(app.p.store.0.get("token").map(String::len), Some(43));
        // An expense typed without a photo goes straight to POST /expenses.
        let mut f = app.new_form();
        f.merchant = "Cafe".into();
        f.amount = "4,50".into();
        app.form = Some(f);
        app.save_form(true);
        app.tick();
        let (id, req) = app
            .p
            .sent
            .iter()
            .rev()
            .find(|(_, r)| r.path == "/api/v1/expenses" && r.method == "POST")
            .cloned()
            .unwrap();
        assert_eq!(req.bearer.as_deref().map(str::len), Some(43));
        let body: serde_json::Value = serde_json::from_slice(req.body.as_deref().unwrap()).unwrap();
        assert_eq!(body["amount"], "4.50");
        assert_eq!(body["date"], "2026-10-23");
        // The phone was revoked meanwhile.
        reply(
            &mut app,
            id,
            401,
            r#"{"error":{"code":"not_paired","message":"x"}}"#,
        );
        app.tick();
        assert!(app.outbox.unpaired);
        assert_eq!(app.outbox.items.len(), 1, "the outbox stays on the phone");
        assert_eq!(
            app.banner.as_ref().map(|b| b.1.as_str()),
            Some(msg::DISCONNECTED)
        );
        // not_paired is the one answer that ends the pairing (revision 3).
        assert!(app.token.is_none());
        assert!(!app.p.store.0.contains_key("token"));
        assert_eq!(app.screen, Screen::Pair);
        assert_eq!(app.pair_reason, Some(msg::WAS_DISCONNECTED));
        // Validation before queueing.
        let mut f = app.new_form();
        f.amount = "1.005".into();
        f.merchant = "X".into();
        app.form = Some(f);
        app.save_form(true);
        assert!(
            app.form
                .as_ref()
                .unwrap()
                .error
                .as_deref()
                .unwrap()
                .contains("2 decimal")
        );
    }

    /// mobile-capture.md AT26 (phone part): the QR code's `#pair=` fragment fills in
    /// the code and pairs; the fragment is in no request.
    #[test]
    fn at26_pair_code_from_fragment() {
        let url = api::pair_url("capture.example.com", "abcd2345");
        let fragment = format!("#{}", url.split_once('#').unwrap().1);
        let mut app = CaptureApp::new(Fake {
            online: true,
            loaded: Some(Vec::new()),
            fragment: Some(fragment),
            ..Fake::default()
        });
        app.tick();
        assert_eq!(app.pair_code, "ABCD2345");
        assert_eq!(app.screen, Screen::Pair);
        let (_, req) = app.p.sent.last().cloned().unwrap();
        assert_eq!((req.method, req.path.as_str()), ("POST", "/api/v1/pair"));
        let body: serde_json::Value = serde_json::from_slice(req.body.as_deref().unwrap()).unwrap();
        assert_eq!(body["code"], "ABCD2345");
        assert_eq!(body["device_name"], "Test phone");
        for (_, r) in &app.p.sent {
            assert!(
                !r.path.contains('#') && !r.path.contains("pair="),
                "{}",
                r.path
            );
        }
        // A fragment that isn't a code is ignored.
        let mut app = CaptureApp::new(Fake {
            online: true,
            loaded: Some(Vec::new()),
            fragment: Some("#pair=nope".into()),
            ..Fake::default()
        });
        app.tick();
        assert!(app.pair_code.is_empty());
        assert!(app.p.sent.is_empty());
    }

    /// mobile-capture.md revision 3, the cause of "asks to pair again": a paired
    /// phone opening the page again from an address that still carries the used
    /// `#pair=` code (Chrome's history or address-bar suggestion of the QR address,
    /// a home-screen shortcut made from it) must stay paired; it must not drop the
    /// stored token and try the old code.
    #[test]
    fn reopening_the_qr_address_keeps_the_pairing() {
        let token = "t".repeat(43);
        let mut app = CaptureApp::new(Fake {
            online: true,
            loaded: Some(vec![("token".to_owned(), token.clone())]),
            fragment: Some("#pair=ABCD2345".into()),
            ..Fake::default()
        });
        app.tick();
        assert_eq!(app.screen, Screen::Home, "still paired");
        assert_eq!(app.token.as_deref(), Some(token.as_str()));
        assert!(
            !app.p.sent.iter().any(|(_, r)| r.path == "/api/v1/pair"),
            "the used code is not tried again"
        );
    }

    fn paired_app(online: bool) -> CaptureApp<Fake> {
        let mut app = CaptureApp::new(Fake {
            online,
            loaded: Some(vec![("token".to_owned(), "t".repeat(43))]),
            ..Fake::default()
        });
        app.tick();
        assert_eq!(app.screen, Screen::Home);
        app
    }

    fn lists_request(app: &CaptureApp<Fake>) -> u64 {
        app.p
            .sent
            .iter()
            .rev()
            .find(|(_, r)| r.path == "/api/v1/lists")
            .map(|(id, _)| *id)
            .unwrap()
    }

    /// mobile-capture.md AT33: Access's sign-in (a 302 or an HTML page) keeps the
    /// token and asks to sign in again; `not_paired` clears it; a network failure
    /// keeps it.
    #[test]
    fn at33_only_not_paired_ends_the_pairing() {
        for (status, body) in [
            (302, ""),
            (
                200,
                "<!DOCTYPE html><html><title>Sign in ・ Cloudflare Access</title>",
            ),
            (
                401,
                r#"{"error":{"code":"not_signed_in","message":"Not signed in"}}"#,
            ),
        ] {
            let mut app = paired_app(true);
            let id = lists_request(&app);
            reply(&mut app, id, status, body);
            app.tick();
            assert!(app.token.is_some(), "{status}: token kept");
            assert!(app.signin, "{status}: sign in again");
            assert_eq!(app.screen, Screen::Home);
            assert!(
                app.lists.book_name.is_empty(),
                "the HTML is not taken as lists"
            );
            // Sign in reloads the page; the pairing stays.
            app.p.reload();
            assert_eq!(app.p.reloads, 1);
        }
        // The outbox treats the sign-in page as "try again", never as unpaired.
        let r = Response {
            status: 302,
            body: Vec::new(),
        };
        assert_eq!(
            classify(&r),
            Err(Outcome::Retry {
                message: msg::SIGN_IN_AGAIN.into()
            })
        );
        // A network failure keeps the token.
        let mut app = paired_app(true);
        let id = lists_request(&app);
        reply(&mut app, id, 0, "");
        app.tick();
        assert!(app.token.is_some());
        assert!(!app.signin);
        // not_paired clears it and says why.
        let mut app = paired_app(true);
        let id = lists_request(&app);
        reply(
            &mut app,
            id,
            401,
            r#"{"error":{"code":"not_paired","message":"x"}}"#,
        );
        app.tick();
        assert!(app.token.is_none());
        assert_eq!(app.screen, Screen::Pair);
        assert_eq!(app.pair_reason, Some(msg::WAS_DISCONNECTED));
        // ... and remembers it across a restart.
        let entries: Vec<(String, String)> = app.p.store.0.clone().into_iter().collect();
        let mut again = CaptureApp::new(Fake {
            online: true,
            loaded: Some(entries),
            ..Fake::default()
        });
        again.tick();
        assert_eq!(again.screen, Screen::Pair);
        assert_eq!(again.pair_reason, Some(msg::WAS_DISCONNECTED));
    }

    fn pair_reply(app: &mut CaptureApp<Fake>) {
        let code = api::pair_url("capture.example.com", "ABCD2345");
        app.p.fragment = Some(format!("#{}", code.split_once('#').unwrap().1));
        app.tick();
        let (id, req) = app.p.sent.last().cloned().unwrap();
        assert_eq!(req.path, "/api/v1/pair");
        reply(
            app,
            id,
            201,
            &format!(r#"{{"device_id":"d","device_token":"{}"}}"#, "k".repeat(43)),
        );
    }

    /// mobile-capture.md AT34: pairing waits for the storage write; a failed write
    /// shows the private-browsing message; the token survives a restart.
    #[test]
    fn at34_pairing_is_stored_before_home_and_survives_a_restart() {
        // A failed write.
        let mut app = CaptureApp::new(Fake {
            online: true,
            loaded: Some(Vec::new()),
            fail_writes: true,
            ..Fake::default()
        });
        pair_reply(&mut app);
        app.tick();
        assert_eq!(app.screen, Screen::Pair);
        assert_eq!(app.pair_error.as_deref(), Some(msg::PAIRING_NOT_SAVED));
        assert!(app.token.is_none());
        // A write that completes: Home only after it, persistence asked, marker set.
        let mut app = CaptureApp::new(Fake {
            online: true,
            loaded: Some(Vec::new()),
            ..Fake::default()
        });
        let code = api::pair_url("capture.example.com", "ABCD2345");
        app.p.fragment = Some(format!("#{}", code.split_once('#').unwrap().1));
        app.tick();
        let (id, _) = app.p.sent.last().cloned().unwrap();
        reply(
            &mut app,
            id,
            201,
            &format!(r#"{{"device_id":"d","device_token":"{}"}}"#, "k".repeat(43)),
        );
        // The answer arrives, the write is started; it completes in a later poll.
        let answers = std::mem::take(&mut app.p.answers);
        for (id, r) in answers {
            let pos = app.pending.iter().position(|(p, _)| *p == id).unwrap();
            let (_, what) = app.pending.remove(pos);
            app.answer(what, r);
        }
        assert_eq!(app.screen, Screen::Pair, "not before the write completes");
        assert!(app.saving.is_some());
        app.tick();
        assert_eq!(app.screen, Screen::Home);
        assert!(app.p.marker);
        assert!(app.p.persist_asked >= 1);
        // A restart with the stored entries: still paired, persistence asked again.
        let entries: Vec<(String, String)> = app.p.store.0.clone().into_iter().collect();
        let mut again = CaptureApp::new(Fake {
            online: true,
            loaded: Some(entries),
            ..Fake::default()
        });
        again.tick();
        assert_eq!(again.screen, Screen::Home);
        assert_eq!(again.token.as_deref(), Some("k".repeat(43).as_str()));
        assert_eq!(again.p.persist_asked, 1);
        // Storage cleared by the browser: the Pair screen says so.
        let mut cleared = CaptureApp::new(Fake {
            online: true,
            loaded: Some(Vec::new()),
            marker: true,
            ..Fake::default()
        });
        cleared.tick();
        assert_eq!(cleared.pair_reason, Some(msg::STORAGE_CLEARED));
    }

    /// mobile-capture.md AT40: the title bar's first widget is the menu button
    /// ("Menu"), left of the title; its menu opens below it, left-aligned.
    #[test]
    fn at40_menu_button_first_at_the_left() {
        use egui_kittest::kittest::Queryable;
        let app = paired_app(true);
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::vec2(400.0, 800.0))
            .build_ui_state(|ui, app: &mut CaptureApp<Fake>| app.ui(ui), app);
        h.run_steps(3);
        let menu = h.get_by_label("Menu").rect();
        let title = h
            .query_all_by_label_contains("MoneyKeep capture")
            .map(|n| n.rect())
            .next()
            .unwrap();
        assert!(
            menu.max.x <= title.min.x,
            "menu {menu:?} left of title {title:?}"
        );
        assert!(
            (menu.center().y - title.center().y).abs() < 20.0,
            "same row"
        );
        assert!(menu.width() >= 44.0 && menu.height() >= 44.0);
        // Nothing sits left of the menu button in the title row.
        let left_of_menu = h
            .query_all_by_label_contains("")
            .filter(|n| {
                n.rect().max.x <= menu.min.x && (n.rect().center().y - menu.center().y).abs() < 20.0
            })
            .count();
        assert_eq!(left_of_menu, 0);
        h.get_by_label("Menu").click();
        h.run_steps(3);
        let sign_out = h.get_by_label("Sign out").rect();
        assert!(sign_out.min.y >= menu.max.y - 1.0, "below the button");
        assert!((sign_out.min.x - menu.min.x).abs() < 16.0, "left-aligned");
    }

    /// mobile-capture.md revision 5, test 42: five tiles in a grid with their labels;
    /// test 43: the Outbox tile names the count and opens the outbox list.
    #[test]
    fn at42_43_home_tiles_and_the_outbox_list() {
        use egui_kittest::kittest::Queryable;
        let mut app = paired_app(false);
        let mut f = app.new_form();
        f.merchant = "Cafe".into();
        f.amount = "3.00".into();
        app.form = Some(f);
        app.save_form(false);
        assert_eq!(app.outbox.items.len(), 1);
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::vec2(400.0, 800.0))
            .build_ui_state(|ui, app: &mut CaptureApp<Fake>| app.ui(ui), app);
        h.run_steps(3);
        let names = [
            "Take photo",
            "Choose photos",
            "Enter expense",
            "Outbox, 1 waiting",
            "Sent",
        ];
        let rects: Vec<egui::Rect> = names.iter().map(|n| h.get_by_label(n).rect()).collect();
        // A grid of two columns on a phone: rows of two, tiles 120–160 px square.
        for r in &rects {
            assert!((120.0..=161.0).contains(&r.width()), "{r:?}");
            assert!((r.width() - r.height()).abs() < 1.0, "{r:?}");
        }
        assert!((rects[0].top() - rects[1].top()).abs() < 1.0, "same row");
        assert!(rects[1].left() > rects[0].right());
        assert!(rects[2].top() > rects[0].bottom(), "next row");
        assert!((rects[2].left() - rects[0].left()).abs() < 1.0);
        assert!((rects[3].top() - rects[2].top()).abs() < 1.0);
        assert!(rects[4].top() > rects[2].bottom());
        // The lists are not on the home screen.
        assert_eq!(h.query_all_by_label("Edit").count(), 0);
        assert!(h.query_by_label("Nothing sent yet.").is_none());
        // The labels are painted text: no font glyph icons, just the tile names.
        h.get_by_label("Outbox, 1 waiting").click();
        h.run_steps(3);
        assert_eq!(h.query_all_by_label("Edit").count(), 1, "the outbox list");
        assert!(h.query_by_label("Take photo").is_none());
        h.get_by_label("Back").click();
        h.run_steps(3);
        h.get_by_label("Sent").click();
        h.run_steps(3);
        assert!(h.query_by_label("Nothing sent yet.").is_some());
        h.get_by_label("Back").click();
        h.run_steps(3);
        assert!(h.query_by_label("Take photo").is_some());
        // Wider screens: three per row.
        let (cols, side) = tile_layout(600.0);
        assert_eq!(cols, 3);
        assert!((120.0..=160.0).contains(&side));
        assert_eq!(tile_layout(360.0).0, 2);
    }

    #[test]
    fn answers_are_classified() {
        let r = |status, body: &str| Response {
            status,
            body: body.as_bytes().to_vec(),
        };
        assert!(matches!(classify(&r(0, "")), Err(Outcome::Retry { .. })));
        assert!(matches!(classify(&r(503, "")), Err(Outcome::Retry { .. })));
        assert!(matches!(classify(&r(507, "")), Err(Outcome::Retry { .. })));
        assert!(
            matches!(classify(&r(422, r#"{"error":{"code":"invalid","message":"Bad"}}"#)), Err(Outcome::Refused { message }) if message == "Bad")
        );
        assert_eq!(
            classify(&r(401, r#"{"error":{"code":"not_paired","message":""}}"#)),
            Err(Outcome::Unpaired)
        );
        assert!(classify(&r(201, "{}")).is_ok());
    }
}
