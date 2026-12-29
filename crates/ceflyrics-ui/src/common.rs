//! Lo que comparten la consola y el control: las vistas previas y los íconos.

use ceflyrics_core::api::MediaItem;
use ceflyrics_core::state::{MediaKind, OnAirState, OutputMode, Slide};
use ceflyrics_core::theme::{Background, Theme, default_theme};
use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = CefMotor)]
    fn preview(stage: &web_sys::HtmlElement, now: &js_sys::Function, playback: bool) -> js_sys::Function;

    #[wasm_bindgen(js_namespace = CefMotor)]
    pub fn animate(node: &web_sys::Element, frames: &str, options: &str);
}

/// Una vista de lo proyectado, con el mismo motor que las salidas. `now`: la hora de la PC.
/// `plays`: los videos corren, sin sonido, en lugar de mostrar su miniatura.
#[component]
pub fn Screen(
    #[prop(into)] id: String,
    #[prop(into)] state: Signal<OnAirState>,
    #[prop(optional, into)] aspect: Signal<Option<String>>,
    #[prop(default = js_sys::Date::now)] now: fn() -> f64,
    #[prop(optional)] plays: bool,
) -> impl IntoView {
    let stage = NodeRef::<html::Div>::new();
    Effect::new(move |render: Option<Option<js_sys::Function>>| {
        let state = state.with(|state| serde_json::to_string(state).unwrap_or_default());
        let render = render.flatten().or_else(|| {
            let clock = Closure::<dyn Fn() -> f64>::new(now).into_js_value();
            Some(preview(&*stage.get()?, clock.unchecked_ref(), plays))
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
        "heart" => {
            r#"<path d="M12 19.5S4 15 4 9.4A4.3 4.3 0 0 1 12 7.2a4.3 4.3 0 0 1 8 2.2c0 5.6-8 10.1-8 10.1Z" stroke-linejoin="round"/>"#
        }
        "corner" => {
            r#"<rect x="3.5" y="5" width="17" height="14" rx="2"/><rect x="12.5" y="7.5" width="5.5" height="4" rx=".8" fill="currentColor" stroke="none"/>"#
        }
        "full" => {
            r#"<rect x="3.5" y="5" width="17" height="14" rx="2"/><rect x="6.5" y="8" width="11" height="8" rx=".8" fill="currentColor" stroke="none"/>"#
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
        "search" => r#"<circle cx="10.5" cy="10.5" r="6"/><path d="m15 15 5 5" stroke-linecap="round"/>"#,
        "light" => r#"<circle cx="12" cy="12" r="8"/><path d="M12 4a8 8 0 0 1 0 16Z" fill="currentColor"/>"#,
        "up" => r#"<path d="m6 14.5 6-6 6 6" stroke-linecap="round" stroke-linejoin="round"/>"#,
        "down" => r#"<path d="m6 9.5 6 6 6-6" stroke-linecap="round" stroke-linejoin="round"/>"#,
        "previous" => r#"<path d="m14.5 6-6 6 6 6" stroke-linecap="round" stroke-linejoin="round"/>"#,
        "next" => r#"<path d="m9.5 6 6 6-6 6" stroke-linecap="round" stroke-linejoin="round"/>"#,
        "close" => r#"<path d="m6 6 12 12M18 6 6 18" stroke-linecap="round"/>"#,
        "more" => {
            r#"<rect x="4.5" y="4.5" width="6" height="6" rx="1.5"/><rect x="13.5" y="4.5" width="6" height="6" rx="1.5"/><rect x="4.5" y="13.5" width="6" height="6" rx="1.5"/><rect x="13.5" y="13.5" width="6" height="6" rx="1.5"/>"#
        }
        "black" => r#"<rect x="3.5" y="5.5" width="17" height="13" rx="2" fill="currentColor"/>"#,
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

// El color que domina un fondo: el del medio, si es un degradado.
fn main_color(css: &str) -> Option<&str> {
    let colors: Vec<&str> = css
        .match_indices('#')
        .filter_map(|(start, _)| css.get(start..start + 7))
        .filter(|color| color[1..].chars().all(|ch| ch.is_ascii_hexdigit()))
        .collect();
    colors.get(colors.len().checked_sub(1)? / 2).copied()
}

/// La sala toma el color de lo que está al aire. Devuelve la foto que la tiñe, si hay una.
pub fn paint_room(
    on_air: Signal<OnAirState>,
    tint: Signal<bool>,
    fallback: impl Fn() -> Option<Theme> + Send + Sync + 'static,
) -> Memo<Option<String>> {
    let backdrop = Memo::new(move |_| {
        on_air.with(|state| {
            let slide = state.slide.as_ref();
            if let Some(media) = slide.and_then(|slide| slide.media.as_ref()) {
                return Background::Image { url: media.url.clone(), thumb: media.thumb.clone() };
            }
            slide.and_then(|slide| slide.theme.clone()).or_else(&fallback).unwrap_or_else(default_theme).background
        })
    });
    let mode = Memo::new(move |_| on_air.with(|state| state.mode));
    Effect::new(move |_| {
        let backdrop = backdrop.get();
        let color = match (tint.get(), mode.get(), &backdrop) {
            (false, ..) => "#5a5a5a",
            (_, OutputMode::Black, _) => "#222222",
            (_, OutputMode::Wallpaper, _) => "#12403d",
            (_, _, Background::Css { value }) => main_color(value).unwrap_or("#5a5a5a"),
            _ => "#444444",
        };
        let root = document().document_element().and_then(|root| root.dyn_into::<web_sys::HtmlElement>().ok());
        if let Some(root) = root {
            let _ = root.style().set_property("--sala-color", color);
        }
    });
    Memo::new(move |_| match backdrop.get() {
        _ if !tint.get() || matches!(mode.get(), OutputMode::Black | OutputMode::Wallpaper) => None,
        Background::Image { thumb, .. } | Background::Video { thumb, .. } => thumb,
        Background::Css { .. } => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_sala_toma_el_color_del_medio_del_degradado() {
        assert_eq!(main_color("linear-gradient(160deg, #2b1b4d, #a2415f 60%, #f0a04b)"), Some("#a2415f"));
        assert_eq!(main_color("radial-gradient(circle at 50% 40%, #1b2440, #05070d 75%)"), Some("#1b2440"));
        assert_eq!(main_color("#000000"), Some("#000000"));
        assert_eq!(main_color("red"), None);
        assert_eq!(main_color("#ñandú é"), None);
    }
}
