//! The browser layer: Fetch to the page's own origin, IndexedDB for the outbox and
//! token, `<input type="file">` for the camera and photo picker, and a canvas for
//! scaling and re-encoding photos (HTML Living Standard, Fetch and IndexedDB
//! specifications; wasm-bindgen / web-sys documentation).
//!
//! Callbacks run on the browser's event loop and leave their results in a shared
//! queue that the egui frame reads through [`Platform`].

use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

use crate::outbox::Storage;
use crate::photo;
use crate::ui::{PickedPhoto, Platform, Request, Response};

const DB_NAME: &str = "moneykeep-capture";
const STORE: &str = "kv";

#[derive(Default)]
struct Shared {
    next: u64,
    answers: Vec<(u64, Response)>,
    photos: Vec<Result<PickedPhoto, String>>,
    loaded: Option<Vec<(String, String)>>,
    db: Option<web_sys::IdbDatabase>,
    /// Writes made before the database opened.
    queued: Vec<(String, Option<String>)>,
}

/// IndexedDB key/value storage (writes are fire-and-forget).
pub struct WebStore {
    shared: Rc<RefCell<Shared>>,
}

impl std::fmt::Debug for WebStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WebStore")
    }
}

fn write(db: &web_sys::IdbDatabase, key: &str, value: Option<&str>) {
    let Ok(tx) = db.transaction_with_str_and_mode(STORE, web_sys::IdbTransactionMode::Readwrite)
    else {
        return;
    };
    let Ok(store) = tx.object_store(STORE) else {
        return;
    };
    let k = JsValue::from_str(key);
    let _ = match value {
        Some(v) => store.put_with_key(&JsValue::from_str(v), &k),
        None => store.delete(&k),
    };
}

impl Storage for WebStore {
    fn put(&mut self, key: &str, value: &str) {
        let mut s = self.shared.borrow_mut();
        match &s.db {
            Some(db) => write(db, key, Some(value)),
            None => s.queued.push((key.to_owned(), Some(value.to_owned()))),
        }
    }
    fn delete(&mut self, key: &str) {
        let mut s = self.shared.borrow_mut();
        match &s.db {
            Some(db) => write(db, key, None),
            None => s.queued.push((key.to_owned(), None)),
        }
    }
}

/// The browser behind the phone app.
pub struct WebPlatform {
    shared: Rc<RefCell<Shared>>,
    store: WebStore,
}

impl std::fmt::Debug for WebPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WebPlatform")
    }
}

impl WebPlatform {
    pub fn new() -> Self {
        let shared = Rc::new(RefCell::new(Shared::default()));
        open_db(shared.clone());
        Self {
            store: WebStore {
                shared: shared.clone(),
            },
            shared,
        }
    }
}

impl Default for WebPlatform {
    fn default() -> Self {
        Self::new()
    }
}

/// A JS callback for a request event, leaked for the request's lifetime (one per
/// request; requests are few).
fn on(f: impl FnOnce() + 'static) -> js_sys::Function {
    Closure::once_into_js(f).unchecked_into()
}

fn open_db(shared: Rc<RefCell<Shared>>) {
    let fail = {
        let shared = shared.clone();
        move || {
            // No IndexedDB (private mode on some browsers): work in memory.
            shared.borrow_mut().loaded = Some(Vec::new());
        }
    };
    let Some(factory) = web_sys::window().and_then(|w| w.indexed_db().ok().flatten()) else {
        fail();
        return;
    };
    let Ok(req) = factory.open_with_u32(DB_NAME, 1) else {
        fail();
        return;
    };
    let upgrade_req = req.clone();
    req.set_onupgradeneeded(Some(&on(move || {
        if let Ok(db) = upgrade_req.result() {
            let db: web_sys::IdbDatabase = db.unchecked_into();
            let _ = db.create_object_store(STORE);
        }
    })));
    let ok_req = req.clone();
    let ok_shared = shared.clone();
    req.set_onsuccess(Some(&on(move || {
        let Ok(db) = ok_req.result() else {
            ok_shared.borrow_mut().loaded = Some(Vec::new());
            return;
        };
        let db: web_sys::IdbDatabase = db.unchecked_into();
        read_all(ok_shared.clone(), db);
    })));
    req.set_onerror(Some(&on(fail)));
}

fn read_all(shared: Rc<RefCell<Shared>>, db: web_sys::IdbDatabase) {
    let finish = {
        let shared = shared.clone();
        let db = db.clone();
        move |pairs: Vec<(String, String)>| {
            let mut s = shared.borrow_mut();
            for (k, v) in std::mem::take(&mut s.queued) {
                write(&db, &k, v.as_deref());
            }
            s.db = Some(db);
            s.loaded = Some(pairs);
        }
    };
    let store = db
        .transaction_with_str(STORE)
        .and_then(|tx| tx.object_store(STORE));
    let Ok(store) = store else {
        finish(Vec::new());
        return;
    };
    let (Ok(keys_req), Ok(vals_req)) = (store.get_all_keys(), store.get_all()) else {
        finish(Vec::new());
        return;
    };
    // Both requests complete in order within the transaction; the values arrive last.
    let keys_holder = keys_req.clone();
    let vals_holder = vals_req.clone();
    vals_req.set_onsuccess(Some(&on(move || {
        let keys = keys_holder
            .result()
            .ok()
            .map(|v| js_sys::Array::from(&v))
            .unwrap_or_default();
        let vals = vals_holder
            .result()
            .ok()
            .map(|v| js_sys::Array::from(&v))
            .unwrap_or_default();
        let pairs = keys
            .iter()
            .zip(vals.iter())
            .filter_map(|(k, v)| Some((k.as_string()?, v.as_string()?)))
            .collect();
        finish(pairs);
    })));
}

async fn fetch(req: Request) -> Response {
    let fail = Response {
        status: 0,
        body: Vec::new(),
    };
    let Some(window) = web_sys::window() else {
        return fail;
    };
    let init = web_sys::RequestInit::new();
    init.set_method(req.method);
    let Ok(headers) = web_sys::Headers::new() else {
        return fail;
    };
    if let Some(ct) = req.content_type {
        let _ = headers.set("Content-Type", ct);
    }
    if let Some(t) = &req.bearer {
        let _ = headers.set("Authorization", &format!("Bearer {t}"));
    }
    init.set_headers(&headers);
    if let Some(b) = &req.body {
        let arr = js_sys::Uint8Array::from(b.as_slice());
        init.set_body(&arr);
    }
    let Ok(request) = web_sys::Request::new_with_str_and_init(&req.path, &init) else {
        return fail;
    };
    let Ok(resp) = JsFuture::from(window.fetch_with_request(&request)).await else {
        return fail;
    };
    let resp: web_sys::Response = resp.unchecked_into();
    let status = resp.status();
    let body = match resp.array_buffer() {
        Ok(p) => match JsFuture::from(p).await {
            Ok(buf) => js_sys::Uint8Array::new(&buf).to_vec(),
            Err(_) => Vec::new(),
        },
        Err(_) => Vec::new(),
    };
    Response { status, body }
}

/// Wait for an element's `load` (or `error`) event.
async fn loaded(img: &web_sys::HtmlImageElement) -> bool {
    let img2 = img.clone();
    let p = js_sys::Promise::new(&mut |resolve, reject| {
        img2.set_onload(Some(&resolve));
        img2.set_onerror(Some(&reject));
    });
    JsFuture::from(p).await.is_ok()
}

/// Draw `img` at `w` × `h` on a new canvas.
fn draw(
    doc: &web_sys::Document,
    img: &web_sys::HtmlImageElement,
    w: u32,
    h: u32,
) -> Option<(
    web_sys::HtmlCanvasElement,
    web_sys::CanvasRenderingContext2d,
)> {
    let canvas: web_sys::HtmlCanvasElement = doc.create_element("canvas").ok()?.dyn_into().ok()?;
    canvas.set_width(w);
    canvas.set_height(h);
    let ctx: web_sys::CanvasRenderingContext2d = canvas.get_context("2d").ok()??.dyn_into().ok()?;
    ctx.draw_image_with_html_image_element_and_dw_and_dh(img, 0.0, 0.0, f64::from(w), f64::from(h))
        .ok()?;
    Some((canvas, ctx))
}

/// Scale a picked file to ≤ 2,400 px and re-encode it as JPEG (drops metadata), with
/// a small RGBA thumbnail.
async fn prepare(file: web_sys::File) -> Result<PickedPhoto, String> {
    let head = match file.slice_with_i32_and_i32(0, 16) {
        Ok(b) => JsFuture::from(b.array_buffer())
            .await
            .map(|buf| js_sys::Uint8Array::new(&buf).to_vec())
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    photo::check_type(&file.type_(), &file.name(), &head).map_err(str::to_owned)?;
    let bad = || mc_capture_api::msg::PHOTO_TYPE.to_owned();
    let doc = web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(bad)?;
    let url = web_sys::Url::create_object_url_with_blob(&file).map_err(|_| bad())?;
    let img = web_sys::HtmlImageElement::new().map_err(|_| bad())?;
    let wait = loaded(&img);
    img.set_src(&url);
    let ok = wait.await;
    let result = async {
        if !ok || img.natural_width() == 0 || img.natural_height() == 0 {
            return Err(bad());
        }
        // Browsers draw images upright by their EXIF orientation.
        let (w, h) = photo::upload_size(img.natural_width(), img.natural_height());
        let (canvas, _) = draw(&doc, &img, w, h).ok_or_else(bad)?;
        let p = js_sys::Promise::new(&mut |resolve, reject| {
            let cb = Closure::once_into_js(move |blob: JsValue| {
                if blob.is_null() {
                    let _ = reject.call0(&JsValue::NULL);
                } else {
                    let _ = resolve.call1(&JsValue::NULL, &blob);
                }
            });
            let _ = canvas.to_blob_with_type_and_encoder_options(
                cb.unchecked_ref(),
                "image/jpeg",
                &JsValue::from_f64(photo::JPEG_QUALITY),
            );
        });
        let blob: web_sys::Blob = JsFuture::from(p).await.map_err(|_| bad())?.unchecked_into();
        let buf = JsFuture::from(blob.array_buffer())
            .await
            .map_err(|_| bad())?;
        let jpeg = js_sys::Uint8Array::new(&buf).to_vec();
        let (tw, th) = photo::thumb_size(w, h);
        let thumb = draw(&doc, &img, tw, th)
            .and_then(|(_, ctx)| {
                ctx.get_image_data(0.0, 0.0, f64::from(tw), f64::from(th))
                    .ok()
            })
            .map(|d| d.data().0)
            .unwrap_or_default();
        Ok(PickedPhoto {
            jpeg,
            width: w,
            height: h,
            thumb,
            thumb_w: tw,
            thumb_h: th,
        })
    }
    .await;
    let _ = web_sys::Url::revoke_object_url(&url);
    result
}

impl Platform for WebPlatform {
    fn now_ms(&self) -> i64 {
        // Milliseconds since 1970 fit an i64 exactly.
        js_sys::Date::now() as i64
    }

    fn today(&self) -> String {
        let d = js_sys::Date::new_0();
        format!(
            "{:04}-{:02}-{:02}",
            d.get_full_year(),
            d.get_month().saturating_add(1),
            d.get_date()
        )
    }

    fn take_fragment(&mut self) -> Option<String> {
        let window = web_sys::window()?;
        let location = window.location();
        let hash = location.hash().ok().filter(|h| h.len() > 1)?;
        // Remove the code from the address bar and history.
        let clean = format!(
            "{}{}",
            location.pathname().unwrap_or_default(),
            location.search().unwrap_or_default()
        );
        if let Ok(history) = window.history() {
            let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&clean));
        }
        Some(hash)
    }

    fn online(&self) -> bool {
        web_sys::window().is_none_or(|w| w.navigator().on_line())
    }

    fn default_device_name(&self) -> String {
        let ua = web_sys::window()
            .and_then(|w| w.navigator().user_agent().ok())
            .unwrap_or_default();
        if ua.contains("iPhone") {
            "iPhone".into()
        } else if ua.contains("iPad") {
            "iPad".into()
        } else if ua.contains("Android") {
            "Android phone".into()
        } else {
            "Phone".into()
        }
    }

    fn random16(&self) -> [u8; 16] {
        let mut b = [0u8; 16];
        if let Some(c) = web_sys::window().and_then(|w| w.crypto().ok()) {
            let _ = c.get_random_values_with_u8_array(&mut b);
        }
        b
    }

    fn send(&mut self, req: Request) -> u64 {
        let id = {
            let mut s = self.shared.borrow_mut();
            s.next += 1;
            s.next
        };
        let shared = self.shared.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let r = fetch(req).await;
            shared.borrow_mut().answers.push((id, r));
        });
        id
    }

    fn poll(&mut self) -> Vec<(u64, Response)> {
        std::mem::take(&mut self.shared.borrow_mut().answers)
    }

    fn pick_photos(&mut self, camera: bool) {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let Some(input) = doc
            .create_element("input")
            .ok()
            .and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok())
        else {
            return;
        };
        input.set_type("file");
        input.set_accept("image/*");
        if camera {
            // HTML `capture`: the rear camera on phones that support it; elsewhere
            // a file picker.
            let _ = input.set_attribute("capture", "environment");
        } else {
            input.set_multiple(true);
        }
        let shared = self.shared.clone();
        let picker = input.clone();
        input.set_onchange(Some(&on(move || {
            let Some(files) = picker.files() else { return };
            for i in 0..files.length() {
                if let Some(f) = files.get(i) {
                    let shared = shared.clone();
                    wasm_bindgen_futures::spawn_local(async move {
                        let r = prepare(f).await;
                        shared.borrow_mut().photos.push(r);
                    });
                }
            }
        })));
        input.click();
    }

    fn poll_photos(&mut self) -> Vec<Result<PickedPhoto, String>> {
        std::mem::take(&mut self.shared.borrow_mut().photos)
    }

    fn storage(&mut self) -> &mut dyn Storage {
        &mut self.store
    }

    fn loaded(&mut self) -> Option<Vec<(String, String)>> {
        self.shared.borrow_mut().loaded.take()
    }
}

/// Start the app on the page's `<canvas id="capture_canvas">` (once per page).
#[cfg(target_arch = "wasm32")]
pub fn start() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let flag = JsValue::from_str("__moneykeepCaptureStarted");
    if js_sys::Reflect::get(&window, &flag).is_ok_and(|v| v.is_truthy()) {
        return;
    }
    let _ = js_sys::Reflect::set(&window, &flag, &JsValue::TRUE);
    wasm_bindgen_futures::spawn_local(async move {
        let Some(canvas) = window
            .document()
            .and_then(|d| d.get_element_by_id("capture_canvas"))
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        else {
            return;
        };
        let _ = eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|_cc| {
                    Ok(Box::new(WebApp(crate::ui::CaptureApp::new(
                        WebPlatform::new(),
                    ))))
                }),
            )
            .await;
    });
}

#[cfg(target_arch = "wasm32")]
struct WebApp(crate::ui::CaptureApp<WebPlatform>);

#[cfg(target_arch = "wasm32")]
impl eframe::App for WebApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Frame::new()
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| self.0.ui(ui));
    }
}
