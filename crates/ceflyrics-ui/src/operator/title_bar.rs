//! La barra de arriba: el buscador, los atajos a mano y, a la derecha, minimizar, maximizar y cerrar. Se
//! puede ocultar; queda una tira chica para volver a mostrarla y mover la ventana.

use ceflyrics_core::api::{Shortcut, ShortcutKind};
use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::JsCast;
use serde_json::json;

use super::bible::SearchBox;
use super::{Console, TYPE_FILTERS, Tab, shortcut_type, type_name};
use crate::bridge::{self, window_action};
use crate::common::{Icon, Screen, Thumb, showing};
use crate::reorder::Reorder;
use crate::running::RunningTimers;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-barra", $($t)* } }; }

const PREVIEW_WIDTH: f64 = 280.0;

fn inner_width() -> f64 {
    window().inner_width().ok().and_then(|width| width.as_f64()).unwrap_or(0.0)
}

// "Lucas 9:23 · RVR1960": en la barra va solo la cita; la versión se ve en la vista previa.
fn name_of(shortcut: &Shortcut) -> String {
    match (shortcut.kind, shortcut.title.rsplit_once(" · ")) {
        (ShortcutKind::Verse, Some((reference, _))) => reference.to_string(),
        _ => shortcut.title.clone(),
    }
}

#[component]
pub fn TitleBar(aspect: Signal<Option<String>>, light: RwSignal<bool>) -> impl IntoView {
    let console = expect_context::<Console>();
    let layout = console.layout;
    let shown = Memo::new(move |_| layout.with(|layout| layout.top));
    let shortcuts = console.shortcuts;
    let reorder = Reorder::new("data-atajo-barra");
    let chosen = console.bar_type;
    // Hasta que se elija uno, el primer tipo que tenga atajos.
    let filter = Memo::new(move |_| {
        chosen.get().unwrap_or_else(|| {
            let has = |id: &str| shortcuts.with(|list| list.iter().any(|item| shortcut_type(item) == id));
            TYPE_FILTERS.iter().map(|(id, _)| *id).find(|id| has(id)).unwrap_or("song")
        })
    });
    let visible = Memo::new(move |_| {
        let list = reorder.draft.get().unwrap_or_else(|| shortcuts.get());
        list.into_iter().filter(|item| shortcut_type(item) == filter.get()).collect::<Vec<_>>()
    });
    let hovered = RwSignal::new(None::<(Shortcut, f64)>);
    let fullscreen = RwSignal::new(false);
    // Lo sabe el programa: maximizada con la barra de tareas oculta, la ventana mide lo mismo que la pantalla.
    let check_fullscreen = move || bridge::load(fullscreen, "window.fullscreen", json!([]));
    spawn_local(check_fullscreen());
    window_event_listener(ev::resize, move |_| spawn_local(check_fullscreen()));

    let release = move |_| {
        if let Some(ids) = reorder.release() {
            console.reorder_shortcuts(ids);
            reorder.draft.set(None);
        }
    };
    let chip = move |shortcut: Shortcut| {
        let id = shortcut.id;
        let show = {
            let shortcut = shortcut.clone();
            move |target: Option<web_sys::EventTarget>| {
                let Some(chip) = target.and_then(|target| target.dyn_into::<web_sys::Element>().ok()) else { return };
                let area = chip.get_bounding_client_rect();
                let center = area.left() + area.width() / 2.0 - PREVIEW_WIDTH / 2.0;
                let left = center.min(inner_width() - PREVIEW_WIDTH - 8.0).max(8.0);
                hovered.set(Some((shortcut.clone(), left)));
            }
        };
        let show_focused = show.clone();
        let picture = match shortcut.media.clone() {
            Some(media) => view! { <Thumb item=media scope="s-barra" /> }.into_any(),
            None if shortcut.kind == ShortcutKind::Song => view! { <Icon name="songs" /> }.into_any(),
            None => view! { <Icon name="bible" /> }.into_any(),
        };
        let name = name_of(&shortcut);
        let is_verse = shortcut.kind == ShortcutKind::Verse;
        let twice = shortcut.clone();
        v! {
            <button
                class="chip"
                class:dragging=move || reorder.dragging.get() == Some(id)
                class:verse=is_verse
                data-atajo-barra=id.to_string()
                title="Mantené apretado y arrastrá para reordenar"
                on:click=move |_| {
                    if !reorder.just_dragged.get_value() {
                        console.use_shortcut(&shortcut);
                    }
                }
                on:dblclick=move |_| {
                    if !reorder.just_dragged.get_value() {
                        console.shortcut_to_air(&twice);
                    }
                }
                on:pointerdown=move |event| {
                    // Se reordena dentro del tipo: los de otros tipos no se mueven entre sí.
                    if visible.with_untracked(Vec::len) > 1 {
                        reorder.press(&event, id, shortcuts);
                    } else {
                        reorder.just_dragged.set_value(false);
                    }
                }
                on:pointermove=move |event| reorder.moved(&event)
                on:pointerup=release
                on:pointercancel=move |_| reorder.cancel()
                on:mouseenter=move |event| show(event.current_target())
                on:mouseleave=move |_| hovered.set(None)
                on:focus=move |event| show_focused(event.current_target())
                on:blur=move |_| hovered.set(None)
            >
                <span class="thumb">{picture}</span>
                <span class="name">{name}</span>
            </button>
        }
    };
    let chips = move || {
        let list = visible.get();
        if !list.is_empty() {
            return list.into_iter().map(chip).collect_view().into_any();
        }
        if !shortcuts.with(Vec::is_empty) {
            return v! { <span class="chip empty">"No hay atajos de este tipo"</span> }.into_any();
        }
        v! {
            <button class="chip empty" on:click=move |_| console.open_tab(Tab::Shortcuts)>
                <span class="thumb"><Icon name="star" /></span>
                <span class="name">"Marcá ★ un versículo, canción o medio para tenerlo acá"</span>
            </button>
        }
        .into_any()
    };
    // Con la rueda del mouse se recorren los atajos que no entran.
    let on_wheel = move |event: web_sys::WheelEvent| {
        let bar = event.current_target().and_then(|bar| bar.dyn_into::<web_sys::Element>().ok());
        if let Some(bar) = bar.filter(|bar| event.delta_y() != 0.0 && bar.scroll_width() > bar.client_width()) {
            event.prevent_default();
            bar.set_scroll_left(bar.scroll_left() + event.delta_y() as i32);
        }
    };
    let has_shortcuts = Memo::new(move |_| shortcuts.with(|list| !list.is_empty()));
    let options = move || {
        TYPE_FILTERS
            .iter()
            .map(|&(id, label)| {
                let count = move || {
                    shortcuts.with(|list| list.iter().filter(|item| shortcut_type(item) == id).count()).to_string()
                };
                v! { <option value=id data-detalle=count prop:selected=move || filter.get() == id>{label}</option> }
            })
            .collect_view()
    };
    let window_buttons = [
        ("minimize", "Minimizar", "M1 5.5h9"),
        ("maximize", "Maximizar o restaurar", "M1.5 1.5h8v8h-8z"),
        ("close", "Cerrar", "m1.5 1.5 8 8m0-8-8 8"),
    ]
    .into_iter()
    .map(|(action, label, shape)| {
        v! {
            <button
                id=format!("ventana-{action}")
                class="window-button"
                class:close=action == "close"
                tabindex="-1"
                aria-label=label
                title=label
                on:click=move |_| window_action(action)
            >
                <svg viewBox="0 0 11 11" width="11" height="11" fill="none" stroke="currentColor" aria-hidden="true">
                    <path d=shape />
                </svg>
            </button>
        }
    })
    .collect_view();

    v! {
        <header class="titlebar" class:fullscreen=fullscreen data-arrastrar="">
            <div class="full" hidden=move || !shown.get()>
            <h1 class="logo"><span>"Ceflyrics"</span></h1>
            <SearchBox />
            <Show when=move || has_shortcuts.get()>
                {move || v! {
                    <select
                        id="barra-atajos-filtro"
                        aria-label="Qué atajos mostrar"
                        on:change:target=move |event| {
                            let value = event.target().value();
                            chosen.set(TYPE_FILTERS.iter().map(|(id, _)| *id).find(|id| *id == value));
                        }
                    >
                        {options}
                    </select>
                }}
            </Show>
            <div class="chips" id="barra-atajos" role="toolbar" aria-label="Atajos" on:wheel=on_wheel>{chips}</div>
            <button
                id="btn-tema"
                class="tool"
                aria-label=move || if light.get() { "Pasar a modo oscuro" } else { "Pasar a modo claro" }
                title=move || if light.get() { "Modo oscuro" } else { "Modo claro" }
                on:click=move |_| light.update(|light| *light = !*light)
            >
                <Icon name="light" />
            </button>
            <button
                id="btn-solo-pantalla"
                class="tool"
                aria-label="Solo pantalla"
                title="Solo pantalla: oculta todo lo demás. Tecla M"
                on:click=move |_| layout.update(|layout| layout.toggle_bare())
            >
                <Icon name="fullscreen" />
            </button>
            <button
                id="btn-ocultar-barra"
                class="tool"
                aria-label="Ocultar la barra de arriba"
                title="Ocultar esta barra"
                on:click=move |_| layout.update(|layout| layout.top = false)
            >
                <Icon name="up" />
            </button>
            </div>
            <div class="slim" hidden=shown>
                <button id="btn-mostrar-barra" title="Tecla /" on:click=move |_| layout.update(|layout| layout.top = true)>
                    <Icon name="down" />
                    "Buscador"
                </button>
                {move || layout.with(|layout| layout.is_bare()).then(|| v! {
                    <button id="btn-mostrar-todo" title="Tecla M o Esc" on:click=move |_| layout.update(|layout| layout.toggle_bare())>
                        <Icon name="fullscreen" />
                        "Mostrar todo"
                    </button>
                })}
            </div>
            // Fuera de lo que se oculta: está siempre, también en Configuración o con la barra oculta.
            <RunningTimers
                on_air=console.on_air
                timers=console.timers
                now=js_sys::Date::now
                call=|method, id| bridge::send(method, json!([id]))
                dispatch=|action| bridge::dispatch(&action)
            />
            <div class="window-buttons">{window_buttons}</div>
        </header>
        {move || {
            // Mientras se arrastra no se muestra: taparía a los demás.
            hovered.get().filter(|_| reorder.dragging.get().is_none()).map(|(shortcut, left)| {
                let slide = console.shortcut_slide(&shortcut);
                let hint = if shortcut.kind == ShortcutKind::Song {
                    "Clic: abrir la canción"
                } else {
                    "Clic: vista previa · Doble clic: al aire"
                };
                v! {
                    <div class="peek" style:left=format!("{left}px") style:width=format!("{PREVIEW_WIDTH}px") role="tooltip">
                        <Screen id="vista-atajo" aspect=aspect state=Signal::stored(showing(Some(slide))) />
                        <div class="peek-info">
                            <strong>{shortcut.title.clone()}</strong>
                            <span>{type_name(shortcut_type(&shortcut))}</span>
                        </div>
                        <small>{hint}</small>
                    </div>
                }
            })
        }}
    }
}
