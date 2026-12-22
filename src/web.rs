// The web app: the same app drawn in a browser page's canvas (docs/web.md).
// What a computer's system does for the desktop apps (src/os.rs), the
// browser does here.

pub mod files;
pub mod notify;
pub mod play;

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

/// Font files fetched before the app starts, by the names `setup_fonts`
/// asks for them with.
static FONTS: std::sync::Mutex<Vec<(String, &'static [u8])>> = std::sync::Mutex::new(Vec::new());

/// The Latin and Korean font the web app draws with, regular and bold
/// (Pretendard: a browser page can't read the system's own fonts).
pub const FONT: &str = "web/Pretendard-Regular.otf";
pub const FONT_BOLD: &str = "web/Pretendard-Bold.otf";

/// A font fetched at the start.
pub fn font(name: &str) -> Option<&'static [u8]> {
    let fonts = FONTS.lock().unwrap_or_else(|e| e.into_inner());
    fonts.iter().find(|(n, _)| n == name).map(|(_, b)| *b)
}

/// The bytes at `url` (a file beside the page).
async fn fetch_bytes(url: &str) -> Option<Vec<u8>> {
    let window = web_sys::window()?;
    let resp = wasm_bindgen_futures::JsFuture::from(window.fetch_with_str(url))
        .await
        .ok()?;
    let resp: web_sys::Response = resp.dyn_into().ok()?;
    if !resp.ok() {
        return None;
    }
    let buf = wasm_bindgen_futures::JsFuture::from(resp.array_buffer().ok()?)
        .await
        .ok()?;
    Some(js_sys::Uint8Array::new(&buf).to_vec())
}

/// Whether the browser is on a Mac, iPhone or iPad: Cmd is the command
/// key there and shortcuts are written with the Mac's symbols.
pub fn on_apple() -> bool {
    static APPLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *APPLE.get_or_init(|| {
        let nav = web_sys::window().map(|w| w.navigator());
        let platform = nav
            .as_ref()
            .and_then(|n| n.platform().ok())
            .unwrap_or_default();
        let agent = nav.and_then(|n| n.user_agent().ok()).unwrap_or_default();
        ["Mac", "iPhone", "iPad", "iPod"]
            .iter()
            .any(|p| platform.contains(p) || agent.contains(p))
    })
}

/// The kind of computer the browser is on that has a Workboard app, as the
/// server's /download/ names it. An iPad says it is a Mac, but has a touch
/// screen.
pub fn computer() -> Option<&'static str> {
    let nav = web_sys::window()?.navigator();
    let platform = nav.platform().unwrap_or_default();
    if platform.starts_with("Mac") && nav.max_touch_points() < 2 {
        Some("mac")
    } else if platform.starts_with("Win") {
        Some("windows")
    } else {
        None
    }
}

/// The team server the page came from ("https://wb.example.com"): the web
/// app is served at /app/ of one. Empty when the page came from somewhere
/// else (a build being tried); `?server=<address>` names one then.
pub fn server() -> String {
    let Some(location) = web_sys::window().map(|w| w.location()) else {
        return String::new();
    };
    let named = location.search().ok().and_then(|q| {
        q.trim_start_matches('?')
            .split('&')
            .find_map(|kv| kv.strip_prefix("server=").map(wb_net::pct_decode))
    });
    if let Some(addr) = named.filter(|a| !a.trim().is_empty()) {
        return addr;
    }
    let served = location
        .pathname()
        .is_ok_and(|p| p == "/app" || p.starts_with("/app/"));
    if served {
        location.origin().unwrap_or_default()
    } else {
        String::new()
    }
}

/// The browser's first language, such as "ko-KR".
pub fn language() -> String {
    web_sys::window()
        .and_then(|w| w.navigator().language())
        .unwrap_or_default()
}

/// A link the browser can show for the file at `path` (its bytes), with
/// the type its name says.
fn blob_url(path: &std::path::Path) -> Option<String> {
    let data = wb_fs::read_shared(path).ok()?;
    let bytes = js_sys::Uint8Array::from(data.as_slice());
    let parts = js_sys::Array::of1(&bytes);
    let bag = web_sys::BlobPropertyBag::new();
    bag.set_type(mime_of(&path.to_string_lossy()));
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &bag).ok()?;
    web_sys::Url::create_object_url_with_blob(&blob).ok()
}

/// What kind of file a name's ending says it is, as browsers name kinds.
pub fn mime_of(name: &str) -> &'static str {
    match name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "m4a" => "audio/mp4",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "txt" | "md" | "csv" | "log" => "text/plain; charset=utf-8",
        "html" | "htm" => "text/html; charset=utf-8",
        "json" => "application/json",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// Open a web address in a new tab, or one of the app's files as the
/// browser shows it (a file it can't show is saved instead).
pub fn open(what: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let is_address = what.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && !what.starts_with('/')
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    if is_address {
        let _ = window.open_with_url_and_target_and_features(what, "_blank", "noopener");
        return;
    }
    let path = std::path::Path::new(what);
    if mime_of(what) == "application/octet-stream" {
        return save(path);
    }
    if let Some(url) = blob_url(path) {
        let _ = window.open_with_url_and_target(&url, "_blank");
    }
}

/// Have the browser save one of the app's files where the person's
/// downloads go, under its own name.
pub fn save(path: &std::path::Path) {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    save_as(path, &name);
}

/// `save`, under this name.
pub fn save_as(path: &std::path::Path, name: &str) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let (Some(url), Ok(a)) = (blob_url(path), document.create_element("a")) else {
        return;
    };
    let Ok(a) = a.dyn_into::<web_sys::HtmlAnchorElement>() else {
        return;
    };
    a.set_href(&url);
    a.set_download(name);
    a.click();
    // (after the browser has started on it)
    wasm_bindgen_futures::spawn_local(async move {
        crate::bg::web::pause(60_000).await;
        let _ = web_sys::Url::revoke_object_url(&url);
    });
}

/// An emoji as the browser draws it, `px` high: premultiplied RGBA rows
/// from the top, the width and the height. None when it can't draw.
pub fn draw_emoji(text: &str, px: u32) -> Option<(Vec<u8>, usize, usize)> {
    thread_local! {
        static CANVAS: std::cell::RefCell<Option<(web_sys::HtmlCanvasElement, web_sys::CanvasRenderingContext2d)>> =
            const { std::cell::RefCell::new(None) };
    }
    CANVAS.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            let canvas: web_sys::HtmlCanvasElement = web_sys::window()?
                .document()?
                .create_element("canvas")
                .ok()?
                .dyn_into()
                .ok()?;
            let attrs = js_sys::Object::new();
            let _ = js_sys::Reflect::set(&attrs, &"willReadFrequently".into(), &JsValue::TRUE);
            let cx: web_sys::CanvasRenderingContext2d = canvas
                .get_context_with_context_options("2d", &attrs)
                .ok()??
                .dyn_into()
                .ok()?;
            *c = Some((canvas, cx));
        }
        let (canvas, cx) = c.as_ref()?;
        // room around it: an emoji made of several (a family, a flag) is
        // wider than one, and some reach above and below the line
        let w = (px * 3).max(8);
        let h = (px * 2).max(8);
        canvas.set_width(w);
        canvas.set_height(h);
        cx.clear_rect(0.0, 0.0, w as f64, h as f64);
        cx.set_font(&format!(
            "{}px \"Apple Color Emoji\", \"Segoe UI Emoji\", \"Noto Color Emoji\", sans-serif",
            px
        ));
        cx.set_text_baseline("middle");
        cx.fill_text(text, px as f64 * 0.25, h as f64 / 2.0).ok()?;
        let data = cx
            .get_image_data(0.0, 0.0, w as f64, h as f64)
            .ok()?
            .data()
            .0;
        // (a canvas gives colors not multiplied by their alpha)
        let mut out = data;
        for p in out.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a < 255 {
                p[0] = (p[0] as u32 * a / 255) as u8;
                p[1] = (p[1] as u32 * a / 255) as u8;
                p[2] = (p[2] as u32 * a / 255) as u8;
            }
        }
        Some((out, w as usize, h as usize))
    })
}

fn log(text: &str) {
    web_sys::console::error_1(&JsValue::from_str(text));
}

/// When the page is hidden or left (the tab closed, another app in front
/// on a phone), what was changed goes to the browser's storage at once
/// instead of a moment later: a closed page writes nothing more.
fn keep_on_leaving() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let save = Closure::<dyn FnMut()>::new(|| {
        crate::model::Data::finish_saving();
        wb_fs::web::save_now();
    });
    for (target, name) in [
        (
            window.document().map(web_sys::EventTarget::from),
            "visibilitychange",
        ),
        (Some(web_sys::EventTarget::from(window.clone())), "pagehide"),
    ] {
        if let Some(t) = target {
            let _ = t.add_event_listener_with_callback(name, save.as_ref().unchecked_ref());
        }
    }
    save.forget();
}

thread_local! {
    static CTX: std::cell::RefCell<Option<egui::Context>> = const { std::cell::RefCell::new(None) };
}

/// Draw again soon: something the browser was asked for has come.
pub fn repaint() {
    CTX.with(|c| {
        if let Some(ctx) = c.borrow().as_ref() {
            ctx.request_repaint();
        }
    });
}

/// Start the app in the page's canvas.
pub fn start() {
    // a panic says where in the browser's console (it ends the app)
    std::panic::set_hook(Box::new(|info| log(&info.to_string())));
    wasm_bindgen_futures::spawn_local(async {
        // the files kept from the last visit, before anything reads one
        // files from outside the page are copies: not kept between visits
        wb_fs::web::forget_below(crate::os::temp_dir());
        if let Err(e) = wb_fs::web::load().await {
            log(&format!("workboard: nothing is kept between visits: {}", e));
        }
        for name in [FONT, FONT_BOLD] {
            let file = name.rsplit('/').next().unwrap_or(name);
            match fetch_bytes(&format!("fonts/{}", file)).await {
                Some(bytes) => FONTS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((name.to_string(), Box::leak(bytes.into_boxed_slice()))),
                None => log(&format!("workboard: the font {} didn't load", file)),
            }
        }
        crate::crashlog::watch(false);
        let Some(canvas) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("workboard"))
            .and_then(|c| c.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        else {
            return log("workboard: the page has no canvas to draw in");
        };
        let started = eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|cc| {
                    CTX.with(|c| *c.borrow_mut() = Some(cc.egui_ctx.clone()));
                    files::watch_paste();
                    notify::start();
                    keep_on_leaving();
                    Ok(Box::new(crate::app::App::new(cc, None)))
                }),
            )
            .await;
        let loading = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("loading"));
        match (started, loading) {
            (Ok(()), Some(l)) => l.remove(),
            (Err(e), l) => {
                log(&format!("workboard: couldn't start: {:?}", e));
                if let Some(l) = l {
                    l.set_text_content(Some(
                        "Workboard couldn't start in this browser. It needs WebGL 2.",
                    ));
                }
            }
            _ => {}
        }
    });
}
