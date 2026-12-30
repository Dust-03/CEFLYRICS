use ceflyrics_core::api::{Shortcut, ShortcutKind};
use leptos::prelude::*;
use leptos::wasm_bindgen::JsCast;

use super::add_many::AddMany;
use super::{Console, TYPE_FILTERS, Tab, shortcut_item, shortcut_type, type_name};
use crate::common::Thumb;
use crate::reorder::Reorder;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-atajos", $($t)* } }; }

#[component]
pub fn ShortcutsPanel() -> impl IntoView {
    let console = expect_context::<Console>();
    let shortcuts = console.shortcuts;
    let filter = RwSignal::new("all");
    let reorder = Reorder::new("data-atajo-id");
    let adding = RwSignal::new(false);
    console.on_home(Tab::Shortcuts, move || {
        filter.set("all");
        adding.set(false);
    });
    let ordered = Memo::new(move |_| reorder.draft.get().unwrap_or_else(|| shortcuts.get()));

    let filters = [("all", "Todo")]
        .into_iter()
        .chain(TYPE_FILTERS)
        .map(|(id, label)| {
            v! { <button class:active=move || filter.get() == id on:click=move |_| filter.set(id)>{label}</button> }
        })
        .collect_view();
    let hint = move || {
        let text = if filter.get() == "all" {
            "Mantené apretado y arrastrá para reordenar"
        } else {
            "Para reordenar, elegí Todo"
        };
        (ordered.with(Vec::len) > 1).then(|| v! { <small class="hint">{text}</small> })
    };
    let release = move |_| {
        if let Some(ids) = reorder.release() {
            console.reorder_shortcuts(ids);
            reorder.draft.set(None);
        }
    };

    let card = move |(index, shortcut): (usize, Shortcut)| {
        let number = index + 1;
        let id = shortcut.id;
        let kind = shortcut_type(&shortcut);
        let key = shortcut_item(&shortcut).and_then(|item| item.key);
        let on_air = move || key.as_deref().is_some_and(|key| console.is_on_air(key));
        let hint = if shortcut.kind == ShortcutKind::Song {
            "Abrir la canción"
        } else {
            "A la vista previa. Doble clic: al aire"
        };
        let picture = match shortcut.media.clone() {
            Some(media) => view! { <Thumb item=media scope="s-atajos" /> }.into_any(),
            None => v! { <span class="text">{shortcut.text.clone()}</span> }.into_any(),
        };
        let title = shortcut.title.clone();
        let (reference, twice) = (shortcut.reference.clone(), shortcut.clone());
        // Con un filtro no se ven todos los lugares: solo se reordena con "Todo".
        let press = move |event: web_sys::PointerEvent| {
            let target = event.target().and_then(|target| target.dyn_into::<web_sys::Element>().ok());
            let on_remove = target.is_some_and(|target| target.closest(".remove").ok().flatten().is_some());
            if filter.get_untracked() == "all" && !on_remove {
                reorder.press(&event, id, shortcuts);
            } else {
                reorder.just_dragged.set_value(false);
            }
        };
        v! {
            <div
                class="card"
                class:on-air=on_air
                class:dragging=move || reorder.dragging.get() == Some(id)
                data-tipo=kind
                data-atajo-id=id.to_string()
                on:pointerdown=press
                on:pointermove=move |event| reorder.moved(&event)
                on:pointerup=release
                on:pointercancel=move |_| reorder.cancel()
            >
                <button
                    class="open"
                    title=hint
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
                >
                    {picture}
                    <span class="foot">
                        <small>{type_name(kind)}</small>
                        <strong>{title.clone()}</strong>
                    </span>
                </button>
                {(number <= 9).then(|| v! { <kbd title=format!("Ctrl+{number}")>{number}</kbd> })}
                <button
                    class="remove"
                    aria-label=format!("Quitar {title}")
                    title="Quitar de atajos"
                    on:click=move |_| console.toggle_shortcut(&reference)
                >
                    "×"
                </button>
            </div>
        }
    };
    let grid = move || {
        let kind = filter.get();
        let visible: Vec<_> = ordered
            .get()
            .into_iter()
            .enumerate()
            .filter(|(_, item)| kind == "all" || shortcut_type(item) == kind)
            .collect();
        if visible.is_empty() {
            let text = if shortcuts.with(Vec::is_empty) {
                "Tocá la estrella ☆ en un versículo, una canción, una foto o un video para tenerlos acá a mano, o Agregar varios para elegir muchos juntos."
            } else {
                "No hay atajos de este tipo."
            };
            return v! { <p class="empty">{text}</p> }.into_any();
        }
        visible.into_iter().map(card).collect_view().into_any()
    };

    v! {
        {move || adding.get().then(|| view! { <AddMany close=Callback::new(move |()| adding.set(false)) /> })}
        <div class="panel" hidden=adding>
            <div class="filters" role="group" aria-label="Filtrar">
                {filters}
                <button id="atajos-varios" class="add" on:click=move |_| adding.set(true)>"+ Agregar varios"</button>
                {hint}
            </div>
            <div class="grid" id="atajos">{grid}</div>
        </div>
    }
}
