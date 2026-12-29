use ceflyrics_core::api::{MediaAddResult, MediaItem};
use ceflyrics_core::media::kind_for_extension;
use ceflyrics_core::state::MediaKind;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};

use super::{Console, ItemKind, PreviewItem, REMOVE_FAILED, Tab};
use crate::bridge::call;
use crate::common::{Thumb, media_slide};

macro_rules! v { ($($t:tt)*) => { view! { class = "s-medios", $($t)* } }; }

const FILTERS: [(Option<MediaKind>, &str); 3] =
    [(None, "Todo"), (Some(MediaKind::Image), "Fotos"), (Some(MediaKind::Video), "Videos")];

// La lista es la de la consola: el programa avisa a todos cuando cambia.
#[component]
pub fn MediaPanel() -> impl IntoView {
    let console = expect_context::<Console>();
    let items = console.media;
    let filter = RwSignal::new(None::<MediaKind>);
    let selected = RwSignal::new(None::<i64>);
    let repeat = RwSignal::new(true);
    let confirm_delete = RwSignal::new(false);
    let message = RwSignal::new(String::new());
    // El nombre que se está escribiendo.
    let new_name = RwSignal::new(None::<String>);
    let name_box = NodeRef::<html::Input>::new();
    Effect::new(move |_| {
        if let Some(input) = name_box.get() {
            let _ = input.focus();
            input.select();
        }
    });
    let clear = move || {
        new_name.set(None);
        selected.set(None);
        confirm_delete.set(false);
    };
    console.on_home(Tab::Media, move || {
        filter.set(None);
        clear();
    });

    let to_item = move |item: &MediaItem| PreviewItem {
        kind: ItemKind::Media,
        key: Some(format!("media:{}", item.id)),
        slide: media_slide(item, repeat.get_untracked()),
    };
    let add = move |_| {
        spawn_local(async move {
            message.set(match call::<MediaAddResult>("media.add", json!([])).await {
                Ok(MediaAddResult { added, rejected }) => {
                    let mut parts = Vec::new();
                    match added {
                        0 => {}
                        1 => parts.push("Se agregó 1 archivo".to_string()),
                        _ => parts.push(format!("Se agregaron {added} archivos")),
                    }
                    if !rejected.is_empty() {
                        parts.push(format!(
                            "No se pudieron agregar (formato no compatible o archivo vacío): {}",
                            rejected.join(", ")
                        ));
                    }
                    parts.join(". ")
                }
                Err(error) => error,
            });
        });
    };
    let remove = move |id: i64| {
        spawn_local(async move {
            confirm_delete.set(false);
            if call::<Value>("media.remove", json!([id])).await.is_ok() {
                clear();
                message.set(String::new());
            } else {
                message.set(REMOVE_FAILED.into());
            }
        });
    };

    // Sin la extensión: no le dice nada a nadie, y en la barra ocupa lugar.
    let start_rename = move |id: i64| {
        let name = items.with_untracked(|items| items.iter().find(|item| item.id == id).map(|item| item.name.clone()));
        new_name.set(name.map(|name| match name.rsplit_once('.') {
            Some((stem, ext)) if kind_for_extension(&ext.to_lowercase()).is_some() => stem.to_string(),
            _ => name,
        }));
    };
    let rename = move |id: i64| {
        let Some(name) = new_name.get_untracked() else { return };
        spawn_local(async move {
            match call::<String>("media.rename", json!([id, name])).await {
                Ok(name) => {
                    new_name.set(None);
                    message.set(String::new());
                    // La vista previa también muestra el nombre.
                    let item = items.with_untracked(|items| items.iter().find(|item| item.id == id).cloned());
                    let key = Some(format!("media:{id}"));
                    let shown =
                        console.preview.with_untracked(|preview| preview.as_ref().is_some_and(|it| it.key == key));
                    if let Some(item) = item.filter(|_| shown) {
                        console.show_preview(to_item(&MediaItem { name, ..item }));
                    }
                }
                Err(error) => message.set(error),
            }
        });
    };
    let is_renaming = Memo::new(move |_| new_name.with(Option::is_some));

    let filters = FILTERS
        .iter()
        .map(|&(kind, label)| {
            v! { <button class:active=move || filter.get() == kind on:click=move |_| filter.set(kind)>{label}</button> }
        })
        .collect_view();
    let tools = move || {
        selected.get().map(|id| {
            // Sin Esc para cancelar: es la tecla que quita lo que está al aire.
            if is_renaming.get() {
                return v! {
                    <input
                        id="medio-nombre"
                        type="text"
                        maxlength="120"
                        aria-label="Nombre del archivo"
                        node_ref=name_box
                        prop:value=move || new_name.get().unwrap_or_default()
                        on:input:target=move |event| new_name.set(Some(event.target().value()))
                        on:keydown=move |event| {
                            if event.key() == "Enter" {
                                rename(id);
                            }
                        }
                    />
                    <button id="medio-nombre-guardar" class="primary" on:click=move |_| rename(id)>"Guardar"</button>
                    <button on:click=move |_| new_name.set(None)>"Cancelar"</button>
                }
                .into_any();
            }
            let reference = StoredValue::new(format!("media:{id}"));
            let is_saved = move || reference.with_value(|reference| console.is_saved(reference));
            v! {
                <button
                    id="medio-atajo"
                    class:primary=is_saved
                    on:click=move |_| reference.with_value(|reference| console.toggle_shortcut(reference))
                >
                    {move || if is_saved() { "★ En atajos" } else { "☆ Atajo" }}
                </button>
                <button id="medio-renombrar" on:click=move |_| start_rename(id)>"Renombrar"</button>
                {move || {
                    if confirm_delete.get() {
                        v! {
                            <button id="medio-borrar-si" class="live" on:click=move |_| remove(id)>"Sí, borrar"</button>
                            <button on:click=move |_| confirm_delete.set(false)>"No"</button>
                        }
                            .into_any()
                    } else {
                        v! { <button id="medio-borrar" on:click=move |_| confirm_delete.set(true)>"Borrar"</button> }.into_any()
                    }
                }}
            }
            .into_any()
        })
    };
    let grid = move || {
        let kind = filter.get();
        let visible: Vec<MediaItem> = items
            .with(|items| items.iter().filter(|item| kind.is_none_or(|kind| item.kind == kind)).cloned().collect());
        if visible.is_empty() {
            let text = if items.with(Vec::is_empty) {
                "Agregá fotos y videos para proyectarlos o usarlos de fondo."
            } else {
                "No hay archivos de este tipo."
            };
            return v! { <p class="empty">{text}</p> }.into_any();
        }
        visible
            .into_iter()
            .map(|item| {
                let id = item.id;
                let key = format!("media:{id}");
                let (one, two) = (item.clone(), item.clone());
                let badge = if item.converting {
                    v! {
                        <span class="badge converting" title="Se está pasando a un formato que reproduzca cualquier tele">
                            "Convirtiendo para la tele…"
                        </span>
                    }
                    .into_any()
                } else {
                    (item.kind == MediaKind::Video).then(|| v! { <span class="badge">"Video"</span> }).into_any()
                };
                v! {
                    <button
                        class="item"
                        class:selected=move || selected.get() == Some(id)
                        class:on-air=move || console.is_on_air(&key)
                        title=item.name.clone()
                        on:click=move |_| {
                            clear();
                            selected.set(Some(id));
                            console.show_preview(to_item(&one));
                        }
                        on:dblclick=move |_| console.send_to_air(to_item(&two))
                    >
                        <Thumb item=item.clone() scope="s-medios" />
                        {badge}
                        <span class="name">{item.name.clone()}</span>
                    </button>
                }
            })
            .collect_view()
            .into_any()
    };

    v! {
        <div class="panel">
            <div class="toolbar">
                <button id="medio-agregar" class="primary" on:click=add>"+ Agregar fotos y videos"</button>
                <div class="filters" role="group" aria-label="Filtrar">{filters}</div>
                <label>
                    <input
                        id="medio-repetir"
                        type="checkbox"
                        prop:checked=repeat
                        on:change:target=move |event| {
                            repeat.set(event.target().checked());
                            // El video que ya está en la vista previa toma el cambio.
                            let id = selected.get_untracked();
                            let video = items.with_untracked(|items| {
                                items.iter().find(|item| Some(item.id) == id && item.kind == MediaKind::Video).map(to_item)
                            });
                            if let Some(video) = video {
                                console.show_preview(video);
                            }
                        }
                    />
                    " Repetir videos"
                </label>
                {tools}
            </div>
            {move || {
                let message = message.get();
                (!message.is_empty()).then(|| v! { <p id="medio-mensaje" class="message">{message}</p> })
            }}
            <div class="grid" id="medios">{grid}</div>
        </div>
    }
}
