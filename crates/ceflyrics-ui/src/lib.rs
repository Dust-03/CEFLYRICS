//! Las pantallas: la consola del operador y el control del celular. Corren en el navegador (WebView2 o
//! el del teléfono) compiladas a WebAssembly. El HTML, los ids y los estilos son los de siempre.

pub mod bridge;
pub mod common;
pub mod control;
pub mod operator;
pub mod reorder;
pub mod running;
pub mod splash;

use leptos::prelude::*;
use leptos::wasm_bindgen::JsCast;

pub fn start<V: IntoView + 'static>(app: impl FnOnce() -> V + 'static) {
    console_error_panic_hook::set_once();
    let root = document().get_element_by_id("app").expect("La página trae #app");
    leptos::mount::mount_to(root.unchecked_into(), app).forget();
}
