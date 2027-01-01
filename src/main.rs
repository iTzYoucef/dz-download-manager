#![windows_subsystem = "windows"]
//! The window, the tray icon and start-up. All the work happens in the library.
use dzdm_core::core::{Core, UiEvent};
use dzdm_core::{i18n, ipc, register, util, win};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::time::Duration;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Icon, ResizeDirection, UserAttentionType, WindowBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use wry::http::{Request, Response};
use wry::{WebContext, WebViewBuilder};

enum Ev {
    Ui(UiEvent),
    Tray(TrayIconEvent),
    Menu(MenuEvent),
}

const JS: &str = "text/javascript; charset=utf-8";
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'";

fn reply(mime: &str, body: impl Into<Cow<'static, [u8]>>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .header("Content-Type", mime)
        .header("Content-Security-Policy", CSP)
        .header("Cache-Control", "no-store")
        .body(body.into())
        .unwrap()
}

fn main() {
    let hidden = std::env::args().any(|a| a == "--hidden");
    let data = util::data_dir();
    let _ = std::fs::create_dir_all(data.join("torrents"));
    let opened = std::env::args().skip(1).find(|a| !a.starts_with("--")).and_then(|a| ipc::hand_in(&data, &a));

    // One instance per user: a second launch only brings the first one forward.
    let lock = std::fs::File::create(data.join("lock")).expect("data folder");
    if lock.try_lock().is_err() {
        if !hidden {
            for _ in 0..25 {
                if ipc::send(&data, opened.as_ref().unwrap_or(&json!({"cmd": "show"}))).is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        return;
    }

    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("runtime");
    let _enter = runtime.enter();

    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let core = Core::new(
        data.clone(),
        Box::new(move |e| {
            let _ = proxy.send_event(Ev::Ui(e));
        }),
    );
    // A copy with a data folder of its own is a trial and must not take the place of the real one.
    if std::env::var_os("DZDM_DATA_DIR").is_none() {
        if let Err(e) = register::browsers(&data) {
            eprintln!("browser registration: {e}");
        }
        if let Err(e) = register::torrents() {
            eprintln!("torrent registration: {e}");
        }
    }
    if let Some(req) = opened {
        let core = core.clone();
        runtime.spawn(async move { core.open_torrent(&req).await });
    }
    {
        let (core, data) = (core.clone(), data.clone());
        runtime.spawn(async move { ipc::serve(core, &data).await });
    }

    let rgba = include_bytes!("../assets/icon64.rgba").to_vec();
    let window = WindowBuilder::new()
        .with_title("Dz Download Manager")
        .with_inner_size(LogicalSize::new(1120.0, 700.0))
        .with_min_inner_size(LogicalSize::new(820.0, 520.0))
        .with_window_icon(Icon::from_rgba(rgba.clone(), 64, 64).ok())
        .with_visible(!hidden)
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_transparent(true)
        .build(&event_loop)
        .expect("window");
    let dark = |theme: &str| theme == "dark" || (theme != "light" && win::system_dark());
    win::aero(window.hwnd(), dark(&core.settings().theme));

    let mut context = WebContext::new(Some(data.join("webview")));
    let (api, handle) = (core.clone(), runtime.handle().clone());
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_transparent(true)
        .with_asynchronous_custom_protocol("dzdm".into(), move |_, req: Request<Vec<u8>>, responder| {
            match req.uri().path() {
                "/api" => {
                    let api = api.clone();
                    handle.spawn(async move {
                        let body: Value = serde_json::from_slice(req.body()).unwrap_or(Value::Null);
                        let out = api.handle(body).await.to_string().into_bytes();
                        responder.respond(reply("application/json", out));
                    });
                }
                "/app.css" => responder.respond(reply("text/css; charset=utf-8", &include_bytes!("../ui/app.css")[..])),
                "/app.js" => responder.respond(reply(JS, &include_bytes!("../ui/app.js")[..])),
                "/glass.js" => responder.respond(reply(JS, &include_bytes!("../ui/glass.js")[..])),
                "/icons.js" => responder.respond(reply(JS, &include_bytes!("../ui/icons.js")[..])),
                "/text.js" => responder.respond(reply(JS, &include_bytes!("../ui/text.js")[..])),
                "/icon.png" => responder.respond(reply("image/png", &include_bytes!("../assets/icon128.png")[..])),
                _ => responder.respond(reply("text/html; charset=utf-8", &include_bytes!("../ui/index.html")[..])),
            }
        })
        .with_navigation_handler(|url| url.starts_with("http://dzdm.localhost") || url.starts_with("dzdm://localhost"))
        .with_url("dzdm://localhost/")
        .build(&window)
        .expect("WebView2");

    let menu = Menu::new();
    let open = MenuItem::new(i18n::text("tray_open", &core.settings().lang), true, None);
    let quit = MenuItem::new(i18n::text("tray_quit", &core.settings().lang), true, None);
    let _ = menu.append_items(&[&open, &quit]);
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Dz Download Manager")
        .with_icon(tray_icon::Icon::from_rgba(rgba, 64, 64).expect("icon"))
        .build()
        .ok();
    let p = event_loop.create_proxy();
    TrayIconEvent::set_event_handler(Some(move |e| {
        let _ = p.send_event(Ev::Tray(e));
    }));
    let p = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e| {
        let _ = p.send_event(Ev::Menu(e));
    })));

    let show = move |w: &tao::window::Window| {
        w.set_visible(true);
        w.set_minimized(false);
        // Windows only lets a background process flash; topmost for a moment gets it in front.
        w.set_always_on_top(true);
        w.set_always_on_top(false);
        w.set_focus();
    };
    let mut runtime = Some(runtime);
    let closing = core.clone();
    let leave = move |flow: &mut ControlFlow, runtime: &mut Option<tokio::runtime::Runtime>| {
        closing.shutdown();
        if let Some(r) = runtime.take() {
            r.shutdown_timeout(Duration::from_secs(2));
        }
        *flow = ControlFlow::Exit;
    };
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let _keep = (&webview, &lock, &context);
        match event {
            Event::UserEvent(Ev::Ui(UiEvent::Show)) => show(&window),
            Event::UserEvent(Ev::Ui(UiEvent::Attention)) => {
                if window.is_visible() && !window.is_focused() {
                    window.request_user_attention(Some(UserAttentionType::Informational));
                }
            }
            Event::UserEvent(Ev::Tray(TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            })) => show(&window),
            Event::UserEvent(Ev::Menu(e)) if e.id == *open.id() => show(&window),
            Event::UserEvent(Ev::Ui(UiEvent::Look)) => {
                let s = core.settings();
                win::aero(window.hwnd(), dark(&s.theme));
                open.set_text(i18n::text("tray_open", &s.lang));
                quit.set_text(i18n::text("tray_quit", &s.lang));
            }
            Event::UserEvent(Ev::Ui(UiEvent::Minimize)) => window.set_minimized(true),
            Event::UserEvent(Ev::Ui(UiEvent::Maximize)) => window.set_maximized(!window.is_maximized()),
            Event::UserEvent(Ev::Ui(UiEvent::Drag)) => {
                let _ = window.drag_window();
            }
            Event::UserEvent(Ev::Ui(UiEvent::Resize(edge))) => {
                use ResizeDirection::*;
                let all = [North, NorthEast, East, SouthEast, South, SouthWest, West, NorthWest];
                if let Some(d) = all.into_iter().nth(edge as usize) {
                    let _ = window.drag_resize_window(d);
                }
            }
            Event::UserEvent(Ev::Ui(UiEvent::Quit)) => leave(flow, &mut runtime),
            Event::UserEvent(Ev::Menu(e)) if e.id == *quit.id() => leave(flow, &mut runtime),
            Event::UserEvent(Ev::Ui(UiEvent::Close))
            | Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                // Keep downloading in the tray; without a tray icon there would be no way back.
                if tray.is_some() {
                    window.set_visible(false);
                } else {
                    leave(flow, &mut runtime);
                }
            }
            _ => {}
        }
    });
}
