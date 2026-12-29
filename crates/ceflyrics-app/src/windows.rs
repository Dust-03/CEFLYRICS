//! La consola y la salida. Port de `src/main/windows.ts`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ceflyrics_core::api::OutputInfo;
use ceflyrics_store::settings::read_setting;
use tauri::webview::{Color, PageLoadEvent};
use tauri::{
    AppHandle, Manager, Monitor, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent, Wry,
};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
};
use webview2_com::ProcessFailedEventHandler;

use crate::app::App;

/// Abrir la salida sola cuando hay un segundo monitor. Apagada de fábrica.
pub const AUTO_OUTPUT_KEY: &str = "output.auto";

pub const OPERATOR: &str = "operator";
const OUTPUT: &str = "output";

#[derive(Default)]
pub struct OutputState {
    /// El monitor donde está la salida; None si va en ventana.
    monitor: Option<Area>,
    monitors: Vec<Area>,
    /// Se cerró porque se desconectó el monitor: al volver se abre sola, aunque la opción esté apagada.
    lost: bool,
}

type Area = (PhysicalPosition<i32>, PhysicalSize<u32>);

// Los videos arrancan con sonido sin esperar un clic, y la salida no se frena aunque quede tapada.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
    --autoplay-policy=no-user-gesture-required --disable-background-timer-throttling \
    --disable-renderer-backgrounding --disable-backgrounding-occluded-windows";

fn builder<'a>(app: &'a App, label: &str, page: &str) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    let mut args = BROWSER_ARGS.to_string();
    // Para manejar las ventanas desde las pruebas.
    if let Ok(port) = std::env::var("CEF_DEBUG_PORT") {
        args += &format!(" --remote-debugging-port={port}");
    }
    WebviewWindowBuilder::new(&app.handle, label, WebviewUrl::App(page.into()))
        .data_directory(app.user_data.join("pantallas"))
        .additional_browser_args(&args)
        .initialization_script(include_str!("teclas.js"))
        // Sin las teclas del navegador (buscar, recargar, imprimir): acá esas teclas son del operador.
        .browser_accelerator_keys(false)
        .general_autofill_enabled(false)
        .disable_drag_drop_handler()
        .visible(false)
}

pub fn operator(handle: &AppHandle) -> Option<WebviewWindow> {
    handle.get_webview_window(OPERATOR)
}

pub fn create_operator(app: &App) -> tauri::Result<()> {
    builder(app, OPERATOR, "operator.html")
        .title("CEFLYRICS")
        .inner_size(1280.0, 800.0)
        .min_inner_size(960.0, 600.0)
        .center()
        // La barra de título, con sus tres botones, la dibuja la consola.
        .decorations(false)
        .shadow(true)
        .background_color(Color(0x0e, 0x13, 0x20, 0xff))
        .on_page_load(|window, payload| {
            if payload.event() == PageLoadEvent::Finished && !window.is_visible().unwrap_or(false) {
                let _ = window.show();
                let _ = window.set_focus();
            }
        })
        .build()?;
    Ok(())
}

/// Abrir el programa de nuevo trae al frente el que ya está.
pub fn focus_operator(handle: &AppHandle) {
    if let Some(window) = operator(handle) {
        if window.is_minimized().unwrap_or(false) {
            let _ = window.unminimize();
        }
        let _ = window.set_focus();
    }
}

pub fn reload(handle: &AppHandle) {
    for window in handle.webview_windows().values() {
        let _ = window.reload();
    }
}

pub fn window_action(window: &WebviewWindow, action: &str) {
    let result = match action {
        "drag" => window.start_dragging(),
        "minimize" => window.minimize(),
        "maximize" if window.is_maximized().unwrap_or(false) => window.unmaximize(),
        "maximize" => window.maximize(),
        "close" => window.close(),
        "fullscreen" => {
            let app: State<'_, Arc<App>> = window.state();
            // En el segundo monitor la salida siempre ocupa toda la pantalla.
            if window.label() == OUTPUT && app.output.lock().unwrap().monitor.is_some() {
                return;
            }
            window.set_fullscreen(!window.is_fullscreen().unwrap_or(false))
        }
        _ => return,
    };
    if let Err(error) = result {
        eprintln!("No se pudo {action} la ventana: {error}");
    }
}

fn area(monitor: &Monitor) -> Area {
    (*monitor.position(), *monitor.size())
}

fn monitors(handle: &AppHandle) -> Vec<Area> {
    handle.available_monitors().unwrap_or_default().iter().map(area).collect()
}

// El monitor de salida es cualquiera que no sea el principal, donde está el operador.
fn external(handle: &AppHandle) -> Option<Area> {
    let primary = handle.primary_monitor().ok().flatten().map(|monitor| *monitor.position());
    monitors(handle).into_iter().find(|(position, _)| Some(*position) != primary)
}

pub fn output_info(app: &App) -> OutputInfo {
    let window = app.handle.get_webview_window(OUTPUT);
    let size = window.as_ref().and_then(|window| window.inner_size().ok()).unwrap_or_default();
    OutputInfo {
        open: window.is_some(),
        fullscreen: window.is_some() && app.output.lock().unwrap().monitor.is_some(),
        displays: monitors(&app.handle).len(),
        width: size.width,
        height: size.height,
    }
}

fn notify(app: &App) {
    app.emit("output", &output_info(app));
}

fn open_output(app: &App, monitor: Option<Area>) {
    if app.handle.get_webview_window(OUTPUT).is_some() {
        return;
    }
    {
        let mut output = app.output.lock().unwrap();
        output.monitor = monitor;
        output.lost = false;
    }
    let window = builder(app, OUTPUT, "output.html")
        .title("CEFLYRICS · Salida")
        .inner_size(1280.0, 720.0)
        .background_color(Color(0, 0, 0, 0xff))
        .decorations(monitor.is_none())
        .focused(false)
        .skip_taskbar(false)
        .build();
    let window = match window {
        Ok(window) => window,
        Err(error) => {
            eprintln!("No se pudo abrir la salida: {error}");
            return;
        }
    };
    if let Some(monitor) = monitor {
        cover(&window, monitor);
    }
    reload_if_crashed(&window);
    let app = app.handle.state::<Arc<App>>().inner().clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Resized(_) | WindowEvent::Destroyed) {
            // Recién cerrada, la ventana todavía figura un momento: se avisa cuando ya no está.
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                std::thread::sleep(Duration::from_millis(30));
                notify(&app);
            });
        }
    });
    let _ = window.show();
}

// Si la pantalla se cae (placa de video, memoria), se vuelve a cargar y pide lo que está al aire.
fn reload_if_crashed(window: &WebviewWindow) {
    const PAUSE: Duration = Duration::from_secs(10);
    let output = window.clone();
    let listen = window.with_webview(move |webview| {
        let mut last = None::<Instant>;
        let handler = ProcessFailedEventHandler::create(Box::new(move |_, event| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            if let Some(event) = event {
                unsafe { event.ProcessFailedKind(&mut kind)? };
            }
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                // De a un intento cada 10 s: una pantalla que se cae al cargar no queda en un ciclo sin pausa.
                let wait = last.map_or(Duration::ZERO, |last| PAUSE.saturating_sub(last.elapsed()));
                last = Some(Instant::now() + wait);
                let output = output.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(wait);
                    let _ = output.reload();
                });
            }
            Ok(())
        }));
        let view = unsafe { webview.controller().CoreWebView2() };
        if let Err(error) = view.and_then(|view| unsafe { view.add_ProcessFailed(&handler, &mut 0) }) {
            eprintln!("No se va a saber si se cae la salida: {error}");
        }
    });
    if let Err(error) = listen {
        eprintln!("No se va a saber si se cae la salida: {error}");
    }
}

fn cover(window: &WebviewWindow, (position, size): Area) {
    let _ = window.set_fullscreen(false);
    let _ = window.set_position(position);
    let _ = window.set_size(size);
    let _ = window.set_fullscreen(true);
}

pub fn toggle_output(app: &App) {
    match app.handle.get_webview_window(OUTPUT) {
        Some(window) => drop(window.close()),
        // Sin otro monitor va en ventana, para no tapar la consola.
        None => open_output(app, external(&app.handle)),
    }
}

pub fn opens_alone(app: &App) -> bool {
    read_setting(&app.db(), AUTO_OUTPUT_KEY).ok().flatten().unwrap_or(false)
}

// Con un segundo monitor la salida se abre sola, si así se eligió; si no, recién cuando se pide.
pub fn start_output(app: &Arc<App>) {
    let windowed = std::env::var("CEF_OUTPUT").is_ok_and(|mode| mode == "window");
    app.output.lock().unwrap().monitors = monitors(&app.handle);
    if windowed {
        open_output(app, None);
    } else if let Some(monitor) = external(&app.handle).filter(|_| opens_alone(app)) {
        open_output(app, Some(monitor));
    }
    // shortcut: tao no avisa cuando se enchufa o cambia un monitor, así que se mira cada un segundo.
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let now = monitors(&app.handle);
            let changed = {
                let mut output = app.output.lock().unwrap();
                let changed = !now.is_empty() && output.monitors != now;
                if changed {
                    output.monitors = now;
                }
                changed
            };
            if changed {
                follow_monitors(&app);
            }
        }
    });
}

// Si se desconecta el monitor se cierra la salida; al volver, se abre de nuevo. Si cambió de resolución o de
// lugar, la salida se vuelve a acomodar.
fn follow_monitors(app: &App) {
    let now = external(&app.handle);
    let window = app.handle.get_webview_window(OUTPUT);
    let (before, lost) = {
        let output = app.output.lock().unwrap();
        (output.monitor, output.lost)
    };
    match (window, before, now) {
        (Some(window), Some(_), None) => {
            app.output.lock().unwrap().lost = true;
            drop(window.close());
        }
        (None, _, Some(monitor)) if lost || opens_alone(app) => open_output(app, Some(monitor)),
        (Some(window), Some(before), Some(monitor)) if before != monitor => {
            app.output.lock().unwrap().monitor = Some(monitor);
            cover(&window, monitor);
        }
        _ => {}
    }
    notify(app);
}
