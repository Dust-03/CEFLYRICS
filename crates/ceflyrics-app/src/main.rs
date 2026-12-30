//! El programa de escritorio. Port de `src/main/index.ts`: arma las ventanas, los datos y la red.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod copies;
mod methods;
mod queue;
mod song_sources;
mod startup;
mod updates;
mod windows;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use app::App;
use queue::Queue;
use serde_json::Value;
use tauri::{AppHandle, Manager, RunEvent, State, WindowEvent};

type Shared = Arc<App>;

const QUEUE_LIMIT: Duration = Duration::from_secs(3);

/// Sin instalar, los datos quedan en el proyecto y no en el perfil del usuario.
fn user_data() -> PathBuf {
    if let Some(folder) = std::env::var_os("CEF_USER_DATA") {
        return folder.into();
    }
    if cfg!(debug_assertions) {
        return concat!(env!("CARGO_MANIFEST_DIR"), "/../../userdata").into();
    }
    // La misma carpeta que usaba la versión de Electron.
    PathBuf::from(std::env::var_os("APPDATA").expect("Windows siempre define APPDATA")).join("ceflyrics")
}

/// Lo que acompaña al programa: biblias de fábrica, FFmpeg, la app del celular y las páginas de la red.
fn resources() -> PathBuf {
    let installed = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("resources")))
        .filter(|folder| folder.is_dir());
    if cfg!(debug_assertions) {
        installed.unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../out-rust/recursos").into())
    } else {
        installed.expect("Falta la carpeta resources junto al programa")
    }
}

// Pedidos de las pantallas. Pueden tardar (diálogos, copias), así que van aparte de la ventana.
#[tauri::command]
async fn call(handle: AppHandle, app: State<'_, Shared>, method: String, args: Vec<Value>) -> Result<String, String> {
    let app = app.inner().clone();
    let run = move || {
        handle.state::<Queue>().settle(QUEUE_LIMIT);
        app.call(&method, &app::from_window(args)).map(|value| app::to_window(&value))
    };
    tauri::async_runtime::spawn_blocking(run).await.map_err(|error| error.to_string())?
}

// En el hilo de la ventana, no en segundo plano: dos cambios seguidos tienen que salir en su orden.
#[tauri::command]
fn dispatch(app: State<'_, Shared>, action: Value) {
    app.dispatch_value(&app::from_window(action));
}

// Lo que se guarda sin esperar respuesta. En el hilo de la ventana solo se anota, así conserva el orden.
#[tauri::command]
fn send(queue: State<'_, Queue>, method: String, args: Vec<Value>) {
    queue.push(method, app::from_window(args));
}

#[tauri::command]
fn window_action(window: tauri::WebviewWindow, action: &str) {
    windows::window_action(&window, action);
}

// El de Windows y no el del complemento de diálogos, que en el hilo de la ventana no se puede esperar.
fn show_error(title: &str, message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, message) = (wide(title), wide(message));
    unsafe { MessageBoxW(std::ptr::null_mut(), message.as_ptr(), title.as_ptr(), MB_ICONERROR) };
}

fn main() {
    let user_data = user_data();
    std::fs::create_dir_all(&user_data).expect("No se pudo crear la carpeta de datos");

    let mut context = tauri::generate_context!();
    // Una sola instancia por carpeta de datos: dos escribirían la misma base y pelearían por el puerto.
    if std::env::var_os("CEF_USER_DATA").is_some() {
        let folder = user_data.to_string_lossy().replace(|ch: char| !ch.is_ascii_alphanumeric(), "-");
        context.config_mut().identifier = format!("ar.ceflyrics.app.{folder}");
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|handle, _args, _folder| windows::focus_operator(handle)))
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol(
            ceflyrics_core::media::MEDIA_SCHEME,
            |context, request, responder| {
                let app = context.app_handle().state::<Shared>().inner().clone();
                tauri::async_runtime::spawn_blocking(move || responder.respond(app.serve_media(&request)));
            },
        )
        .invoke_handler(tauri::generate_handler![call, send, dispatch, window_action])
        .setup(move |tauri_app| {
            let file = user_data.join("ceflyrics.db");
            let app = App::open(tauri_app.handle(), user_data, resources()).unwrap_or_else(|error| {
                // Sin esto el programa se cierra sin decir por qué.
                show_error(
                    "CEFLYRICS no puede abrir sus datos",
                    &format!("{error}\n\nArchivo: {}\nNo lo borres: ahí están las canciones.", file.display()),
                );
                std::process::exit(1)
            });
            tauri_app.manage(app.clone());
            let worker = app.clone();
            tauri_app.manage(Queue::start(move |method, args| {
                if let Err(error) = worker.call(method, args) {
                    eprintln!("{method}: {error}");
                }
            }));
            app.start();
            windows::create_operator(&app)?;
            windows::start_output(&app);
            updates::start(&app);
            copies::start(&app);
            Ok(())
        })
        .build(context)
        .expect("No se pudo abrir CEFLYRICS");

    app.run(|handle, event| match event {
        // La salida sola no sirve: al cerrar la consola se cierra todo.
        RunEvent::WindowEvent { label, event: WindowEvent::Destroyed, .. } if label == windows::OPERATOR => {
            handle.exit(0)
        }
        RunEvent::Exit => {
            handle.state::<Queue>().settle(QUEUE_LIMIT);
            handle.state::<Shared>().stop()
        }
        _ => {}
    });
}
