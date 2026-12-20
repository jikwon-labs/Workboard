// The web app: the same app drawn in a browser page's canvas (docs/web.md).
// What a computer's system does for the desktop apps (src/os.rs), the
// browser does here.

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

fn log(text: &str) {
    web_sys::console::error_1(&JsValue::from_str(text));
}

/// What the browser pasted that isn't text (a picture, files), until the
/// app takes it.
pub fn take_pasted() -> crate::media::Pasted {
    crate::media::Pasted::default()
}

/// Start the app in the page's canvas.
pub fn start() {
    // a panic says where in the browser's console (it ends the app)
    std::panic::set_hook(Box::new(|info| log(&info.to_string())));
    wasm_bindgen_futures::spawn_local(async {
        // the files kept from the last visit, before anything reads one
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
                Box::new(|cc| Ok(Box::new(crate::app::App::new(cc, None)))),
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
