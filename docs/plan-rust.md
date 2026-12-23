# Plan: CEFLYRICS en Rust

Base: rama `prueba-json`, commit `a90a2b0` (2.1.8 más correcciones). El trabajo va en la rama `rust`,
en `D:\Proyectos Claude\CEFLYRICS-rust`. La versión de Electron no se toca hasta que esta la iguale.

## Qué queda en cada lenguaje

| Parte | Tecnología | Por qué |
| --- | --- | --- |
| Lógica, datos, respaldo, importadores | Rust (`crates/ceflyrics-core`, `crates/ceflyrics-store`) | Ya había un porte de la 2.1.1; se pone al día |
| Servidor de teles y celulares | Rust (`crates/ceflyrics-lan`, axum) | Mismos puertos, rutas y mensajes |
| Programa de escritorio | Rust (Tauri 2, WebView2) | Ventanas, diálogos, instalador |
| Consola y control del celular | Rust a WebAssembly (Leptos) | Mismo HTML, CSS e ids: se ve igual y sirven las pruebas |
| Motor de render, página de la tele y ventana del proyector | JavaScript, el de siempre | Las teles viejas no tienen WebAssembly, y el motor tiene que ser uno solo |
| App de Android | Java, la de siempre | Es una cáscara que abre la página del control |

## Lo que no puede cambiar

- Teles y APK 1.2.1 ya instalados: puertos 8787 y 80, `/ws`, `/api/pantalla`, `/api/ceflyrics`,
  `/media/` con Range, el WebSocket del control, PIN, tokens y códigos de cierre.
- La base `ceflyrics.db` (migraciones 1 a 7) y la carpeta de medios, en la misma carpeta de datos.
  Los medios se guardan siempre como `cef-media://media/…`; la traducción a la dirección que usa
  WebView2 se hace solo al mostrar.
- `CEFLYRICS.exe`, la misma carpeta de instalación y la regla de firewall.
- La 2.1.8 instalada se actualiza con `latest.yml`: la primera versión en Rust lo tiene que publicar.

## Etapas

1. Herramientas y estructura.
2. Lógica y datos al día con `git diff v2.1.1 a90a2b0`. El núcleo compila también a WebAssembly.
3. Servidor de red, probado contra las páginas actuales de la tele y del celular.
4. Programa de escritorio.
5. Consola en Leptos.
6. Control del celular en Leptos.
7. Instalador.
8. Comparación con la versión de Electron y pruebas.

Las pruebas usan siempre una carpeta de datos descartable (`CEF_USER_DATA`), nunca la real.

## Cómo se arma

    npm run bibles                              # solo si falta resources/bibles.db
    node scripts/armar-rust.mjs --release       # pantallas y recursos
    cargo build --release -p ceflyrics-app      # target/release/CEFLYRICS.exe
    node scripts/instalador-rust.mjs            # out-rust/instalador

Sin `--release` queda la versión para probar (`target/debug/CEFLYRICS.exe`), con pantallas mucho más pesadas.
No usa trunk ni tauri-cli; sí `wasm-bindgen-cli`, en la misma versión que figura en `Cargo.lock`.

## Cómo se prueba

- `cargo test -p ceflyrics-core -p ceflyrics-store -p ceflyrics-lan -p ceflyrics-app -p ceflyrics-ui`
- Las pruebas de `tests/app` sirven para las dos versiones: con `CEF_RUST=target/release/CEFLYRICS.exe` abren la de
  Rust (`tests/app/programa.ts`). `CEF_RUST_PERFIL` les da un perfil de WebView2 ya creado y ahorra tiempo.
- `scripts/comparar-consumo.mjs` mide memoria, procesador y arranque de cualquiera de las dos.

## Decisiones

- Un solo comando `call(method, args)` entre las pantallas y el programa.
- El CSS salió de los `.svelte`, con una clase por pantalla (`s-…`).
- El motor de render sigue en TypeScript, uno solo para la salida, las teles y las vistas previas.
- WebView2 viene con Windows 11 y casi todos los 10. Si falta, el instalador lo baja de Microsoft.
- La preferencia de modo claro u oscuro vivía en el navegador de Electron: al actualizar vuelve al oscuro.
