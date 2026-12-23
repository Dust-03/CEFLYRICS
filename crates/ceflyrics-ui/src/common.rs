//! Lo que comparten la consola y el control: las vistas previas y los íconos.

use ceflyrics_core::api::MediaItem;
use ceflyrics_core::state::{MediaKind, OnAirState, Slide, SlideMedia};
use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = CefMotor)]
    fn preview(stage: &web_sys::HtmlElement, now: &js_sys::Function) -> js_sys::Function;

    #[wasm_bindgen(js_namespace = CefMotor)]
    pub fn animate(node: &web_sys::Element, frames: &str, options: &str);
}

/// Una vista de lo proyectado, con el mismo motor que las salidas. `now`: la hora de la PC.
#[component]
pub fn Screen(
    #[prop(into)] id: String,
    #[prop(into)] state: Signal<OnAirState>,
    #[prop(optional, into)] aspect: Signal<Option<String>>,
    #[prop(default = js_sys::Date::now)] now: fn() -> f64,
) -> impl IntoView {
    let stage = NodeRef::<html::Div>::new();
    Effect::new(move |render: Option<Option<js_sys::Function>>| {
        let state = state.with(|state| serde_json::to_string(state).unwrap_or_default());
        let render = render.flatten().or_else(|| {
            let clock = Closure::<dyn Fn() -> f64>::new(now).into_js_value();
            Some(preview(&*stage.get()?, clock.unchecked_ref()))
        });
        if let Some(render) = &render {
            let _ = render.call1(&JsValue::NULL, &state.into());
        }
        render
    });
    view! {
        <div class="screen s-pantalla" style:aspect-ratio=move || aspect.get().unwrap_or_else(|| "16 / 9".into())>
            <div id=id node_ref=stage></div>
        </div>
    }
}

/// Un estado que solo muestra esa diapositiva.
pub fn showing(slide: Option<Slide>) -> OnAirState {
    OnAirState { slide, ..OnAirState::initial() }
}

pub fn media_slide(item: &MediaItem, loop_: bool) -> Slide {
    let media = SlideMedia { kind: item.kind, url: item.url.clone(), loop_, thumb: item.thumb.clone() };
    Slide { body: String::new(), title: item.name.clone(), theme: None, media: Some(media) }
}

/// La miniatura de un medio; si no se pudo hacer, la foto entera o el primer segundo del video.
#[component]
pub fn Thumb(item: MediaItem, scope: &'static str) -> impl IntoView {
    match (item.thumb, item.kind) {
        (None, MediaKind::Video) => {
            view! { <video class=scope src=format!("{}#t=1", item.url) preload="metadata" muted></video> }.into_any()
        }
        (thumb, _) => {
            let src = thumb.unwrap_or(item.url);
            view! { <img class=scope src=src alt="" loading="lazy" decoding="async" draggable="false" /> }.into_any()
        }
    }
}

#[component]
pub fn Icon(name: &'static str) -> impl IntoView {
    let shape = match name {
        "bible" => {
            r#"<path d="M5 4h12a2 2 0 0 1 2 2v14H7a2 2 0 0 1-2-2V4Z" stroke-linejoin="round"/><path d="M5 18a2 2 0 0 1 2-2h12M12 7v6M9.5 9.5h5" stroke-linecap="round"/>"#
        }
        "songs" => {
            r#"<path d="M9 18V6l10-2v12" stroke-linejoin="round"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="16.5" cy="16" r="2.5"/>"#
        }
        "media" => {
            r#"<rect x="3.5" y="5" width="17" height="14" rx="2"/><circle cx="9" cy="10" r="1.6"/><path d="m4 17 5-4 3 2.5 3.5-3.5 5 4.5" stroke-linejoin="round"/>"#
        }
        "star" => {
            r#"<path d="m12 4 2.4 5 5.6.8-4 3.9.9 5.5-4.9-2.6-4.9 2.6.9-5.5-4-3.9 5.6-.8L12 4Z" stroke-linejoin="round"/>"#
        }
        "timer" => {
            r#"<circle cx="12" cy="13.5" r="7.5"/><path d="M12 9v4.5l3 2M9.5 3h5" stroke-linecap="round" stroke-linejoin="round"/>"#
        }
        "cast" => {
            r#"<rect x="3.5" y="5" width="17" height="12" rx="2"/><path d="M9 20.5h6M12 17v3.5" stroke-linecap="round"/><path d="M8.5 13.5a3.5 3.5 0 0 1 7 0M6 13.5a6 6 0 0 1 12 0" stroke-linecap="round"/>"#
        }
        "settings" => {
            r#"<path d="M4 7h10M18 7h2M4 17h2M10 17h10" stroke-linecap="round"/><circle cx="16" cy="7" r="2"/><circle cx="8" cy="17" r="2"/>"#
        }
        "palette" => {
            r#"<path d="M3.5 19 8.5 5h1.5l5 14M5.5 13.5h7.5" stroke-linecap="round" stroke-linejoin="round"/><circle cx="18.5" cy="16.5" r="2.5"/>"#
        }
        "keys" => {
            r#"<rect x="3.5" y="6" width="17" height="12" rx="2"/><path d="M7 10h1M11 10h2M16 10h1M8 14h8" stroke-linecap="round"/>"#
        }
        "transfer" => {
            r#"<path d="M7 4v14M3.5 14.5 7 18l3.5-3.5M17 20V6M13.5 9.5 17 6l3.5 3.5" stroke-linecap="round" stroke-linejoin="round"/>"#
        }
        "fullscreen" => {
            r#"<path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" stroke-linecap="round" stroke-linejoin="round"/>"#
        }
        _ => r#"<path d="M5 6h14M5 11h14M5 16h9" stroke-linecap="round"/>"#,
    };
    view! {
        <svg
            viewBox="0 0 24 24"
            width="22"
            height="22"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
            aria-hidden="true"
            inner_html=shape
        ></svg>
    }
}
