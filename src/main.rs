// the Windows app is a window, not a console program: no black console
// window beside it (debug builds keep it for printed messages)
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// the web app leaves out what only a computer has (its windows, menus,
// folders and helper programs), so much of that code has no caller there
#![cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, unused_imports, unused_variables, unused_mut)
)]

mod app;
#[macro_use]
mod bg;
mod control;
mod crashlog;
mod emoji;
mod filters;
mod find_flash;
mod fonts_stamp;
mod hangul;
mod hotkey;
mod i18n;
mod linkpreview;
mod links;
mod model;
mod motion;
mod notifier;
mod os;
mod preview;
mod scrub;
mod single;
mod spotlight;
mod startup;
use wb_sync as sync;
mod media;
mod menubar;
mod theme;
mod timefmt;
mod updater;
// the web app's side of things (a browser instead of a system)
#[cfg(target_arch = "wasm32")]
mod web;
mod widgets;
mod winstate;

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

/// macOS: none, or eframe puts its own "e" icon in the Dock over the
/// bundle's AppIcon. Windows: the logo, for the title bar and the taskbar
/// button (the exe's own icon, from build.rs, is for File Explorer).
#[cfg(not(target_arch = "wasm32"))]
fn window_icon() -> egui::IconData {
    #[cfg(windows)]
    if let Ok(icon) =
        eframe::icon_data::from_png_bytes(include_bytes!("../Resources/AppIcon-256.png"))
    {
        return icon;
    }
    egui::IconData::default()
}

/// The web app: the browser runs this when the page loads.
#[cfg(target_arch = "wasm32")]
fn main() {
    web::start();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    // `workboard mcp`, `workboard ctl ...`: talk to the app already open
    // instead of opening a window (src/control.rs)
    if let Some(code) = control::run(&args) {
        std::process::exit(code);
    }
    let mut screenshot: Option<PathBuf> = None;
    // --size 400x700: the window's size at start (to look at narrow layouts)
    let mut size = winstate::DEFAULT_SIZE;
    let mut size_given = false;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--screenshot" && i + 1 < args.len() {
            screenshot = Some(PathBuf::from(&args[i + 1]));
            i += 1;
        } else if args[i] == "--size" && i + 1 < args.len() {
            if let Some((w, h)) = args[i + 1].split_once('x') {
                if let (Ok(w), Ok(h)) = (w.parse::<f32>(), h.parse::<f32>()) {
                    size = [w, h];
                    size_given = true;
                }
            }
            i += 1;
        }
        i += 1;
    }
    let shot = screenshot.is_some();
    // as it was left last time (not for screenshots, which keep one size)
    let kept = (!shot && !size_given).then(winstate::load).flatten();
    if let Some(k) = kept {
        size = [k.w, k.h];
    }
    // the first start: all of the window on the main screen (Windows)
    let mut first_place = None;
    if kept.is_none() && !shot && !size_given {
        if let Some(screen) = os::main_screen() {
            let (fits, at) = winstate::first(size, screen);
            size = fits;
            first_place = Some(at);
        }
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Workboard")
        .with_icon(window_icon())
        .with_inner_size(size)
        .with_min_inner_size(winstate::MIN_SIZE)
        // like the original: no separate title bar, window buttons sit in the header
        .with_fullsize_content_view(true)
        .with_title_shown(false)
        .with_titlebar_shown(false);
    if let Some(pos) = kept.as_ref().and_then(winstate::place) {
        viewport = viewport.with_position(pos);
    }
    if kept.is_some_and(|k| k.max) {
        viewport = viewport.with_maximized(true);
    }
    if let Some(pos) = first_place {
        viewport = viewport.with_position(pos);
    }
    if shot {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }

    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    // Windows: Direct3D 12 through wgpu, not OpenGL, which virtual machines
    // and PCs without a graphics driver often lack; with no graphics card it
    // draws with Windows' own software renderer (WARP). --opengl: the old way.
    #[cfg(windows)]
    if args.iter().any(|a| a == "--opengl") {
        options.renderer = eframe::Renderer::Glow;
    } else {
        use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
        options.renderer = eframe::Renderer::Wgpu;
        let mut setup = WgpuSetupCreateNew::default();
        // only Direct3D: wgpu's OpenGL picked a software OpenGL over WARP on
        // GitHub's machines and lost the device
        setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
        // a laptop's built-in graphics, not its separate graphics card:
        // drawing the window is light work, and waking the separate card
        // costs battery (egui asks for the faster card unless told;
        // WGPU_POWER_PREF still chooses)
        setup.power_preference = eframe::wgpu::PowerPreference::from_env()
            .unwrap_or(eframe::wgpu::PowerPreference::LowPower);
        options.wgpu_options.wgpu_setup = WgpuSetup::CreateNew(setup);
    }
    // keep a report of every panic for the team server; Windows, with no
    // console to print it on, also says it in a message box
    crashlog::watch(shot);
    #[cfg(target_os = "macos")]
    if shot {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }

    // started by a Windows update: the copy that installed it ends first,
    // or the one-copy rule below would hand this one over to it
    updater::wait_for_old_copy();
    // one copy per data folder; a later one hands its link over (Windows) or
    // brings the first forward (macOS) and ends
    if !shot && single::start() == single::Start::Handed {
        return Ok(());
    }
    // movements are off for a screenshot (one frame) and when the system
    // asks for reduced motion
    motion::set_enabled(!shot && !os::reduce_motion());
    links::listen();
    os::adopt_scenes();
    // iPad: hang up while in the background, so the server pushes instead
    os::follow_background();
    let run = eframe::run_native(
        "Workboard",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, screenshot)))),
    );
    if let Err(e) = &run {
        startup::failed(&e.to_string(), shot);
    }
    run
}
