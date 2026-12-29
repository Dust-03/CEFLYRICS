use ceflyrics_core::keys::{
    KEY_ACTIONS, KeyAction, KeyButton, MAX_BUTTONS, MAX_LABEL, MAX_TEXT, default_key_buttons, key_name, media_hash,
    valid_key,
};
use leptos::prelude::*;
use serde_json::json;

use super::Console;
use crate::bridge;
use crate::common::Thumb;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-teclas", $($t)* } }; }

/// Lo que se borra con un segundo toque, porque se perdería lo escrito.
#[derive(Clone, Copy, PartialEq)]
enum Asking {
    Remove(usize),
    Factory,
}

fn has_content(button: &KeyButton) -> bool {
    !button.text.is_empty() || !button.media.is_empty()
}

/// Se guarda al salir de cada campo, y los botones vuelven corregidos por el programa.
#[component]
pub fn KeysPanel(buttons: RwSignal<Vec<KeyButton>>) -> impl IntoView {
    let console = expect_context::<Console>();
    let draft = RwSignal::new(Vec::<KeyButton>::new());
    // Cada guardado vuelve una vez. Con otro en camino, o con algo a medio escribir, no se aplica: lo pisaría.
    let pending = StoredValue::new(0_u32);
    let typing = StoredValue::new(false);
    Effect::new(move |_| {
        let buttons = buttons.get();
        pending.update_value(|pending| *pending = pending.saturating_sub(1));
        if pending.get_value() == 0 && !typing.get_value() {
            draft.set(buttons);
        }
    });
    let save = move || {
        pending.update_value(|pending| *pending += 1);
        typing.set_value(false);
        bridge::send("keys.save", json!([draft.get_untracked()]));
    };
    let count = Memo::new(move |_| draft.with(Vec::len));
    let is_full = Memo::new(move |_| count.get() >= MAX_BUTTONS);
    let asking = RwSignal::new(None::<Asking>);

    // El botón que espera su tecla. Mientras tanto las de los demás no hacen nada (ver teclas.js).
    let waiting = RwSignal::new(None::<usize>);
    let rejected = RwSignal::new(None::<usize>);
    let mark = |on: bool| {
        if let Some(root) = document().document_element() {
            let _ = root.toggle_attribute_with_force("data-eligiendo-tecla", on);
        }
    };
    Effect::new(move |_| mark(waiting.get().is_some()));
    on_cleanup(move || mark(false));

    let row = move |index: usize| {
        let button = Memo::new(move |_| draft.with(|draft| draft.get(index).cloned()));
        let text_of = move |field: fn(&KeyButton) -> &String| {
            move || button.with(|button| button.as_ref().map(|button| field(button).clone()).unwrap_or_default())
        };
        let (label, key) = (text_of(|button| &button.label), text_of(|button| &button.key));
        let (text, media) = (text_of(|button| &button.text), text_of(|button| &button.media));
        let action = Memo::new(move |_| button.with(|button| button.as_ref().map(|button| button.action)));
        let change = move |change: &dyn Fn(&mut KeyButton)| {
            typing.set_value(true);
            draft.update(|draft| {
                if let Some(button) = draft.get_mut(index) {
                    change(button);
                }
            });
        };
        // Una tecla hace una sola cosa: si otro botón la tenía, la pierde.
        let set_key = move |key: String| {
            draft.update(|draft| {
                for (other, button) in draft.iter_mut().enumerate() {
                    if other == index {
                        button.key = key.clone();
                    } else if button.key == key {
                        button.key.clear();
                    }
                }
            });
            save();
        };
        let is_waiting = move || waiting.get() == Some(index);
        let on_key = move |event: web_sys::KeyboardEvent| {
            let key = event.key();
            // Con Tab se sigue de largo, como en cualquier campo.
            if !is_waiting() || key == "Tab" {
                return;
            }
            event.prevent_default();
            event.stop_propagation();
            if matches!(
                key.as_str(),
                "Shift" | "Control" | "Alt" | "AltGraph" | "Meta" | "CapsLock" | "NumLock" | "Dead"
            ) {
                return;
            }
            match valid_key(&key) {
                Some(key) => {
                    waiting.set(None);
                    rejected.set(None);
                    set_key(key);
                }
                None => rejected.set(Some(index)),
            }
        };
        let set_action = move |action: KeyAction| {
            change(&|button| {
                // El nombre que venía puesto acompaña a lo que hace; uno elegido se respeta.
                if button.label.is_empty() || button.label == button.action.short_name() {
                    button.label = action.short_name().into();
                }
                button.action = action;
            });
            save();
        };
        let actions = KEY_ACTIONS
            .iter()
            .map(|&(value, name)| {
                let id = json!(value).as_str().map(String::from);
                v! { <option value=id prop:selected=move || action.get() == Some(value)>{name}</option> }
            })
            .collect_view();
        let remove = move |_: web_sys::MouseEvent| {
            let filled = button.with_untracked(|button| button.as_ref().is_some_and(has_content));
            if filled && asking.get_untracked() != Some(Asking::Remove(index)) {
                return asking.set(Some(Asking::Remove(index)));
            }
            asking.set(None);
            draft.update(|draft| drop(draft.remove(index)));
            save();
        };
        let removing = move || asking.get() == Some(Asking::Remove(index));

        let content = move || match action.get() {
            Some(KeyAction::Text) => v! {
                <label class="content">
                    "Texto que se muestra"
                    <textarea
                        id=format!("tecla-texto-{index}")
                        rows="2"
                        maxlength=MAX_TEXT.to_string()
                        placeholder="Ejemplo: Por favor, silenciá el celular"
                        prop:value=text
                        on:input:target=move |event| change(&|button| button.text = event.target().value())
                        on:change=move |_| save()
                    ></textarea>
                </label>
            }
            .into_any(),
            Some(KeyAction::Media) => {
                let items = console.media;
                let chosen =
                    move || items.with(|items| items.iter().find(|item| media_hash(&item.url) == media()).cloned());
                let first = move || match (media().is_empty(), chosen().is_some(), items.with(Vec::is_empty)) {
                    (true, _, true) => "Todavía no hay fotos ni videos: agregalos en Medios",
                    (false, false, _) => "El archivo se borró: elegí otro",
                    _ => "Elegí una foto o un video",
                };
                let options = move || {
                    items
                        .get()
                        .into_iter()
                        .map(|item| {
                            let hash = media_hash(&item.url).to_string();
                            let value = hash.clone();
                            v! { <option value=value prop:selected=move || media() == hash>{item.name}</option> }
                        })
                        .collect_view()
                };
                v! {
                    <div class="content media">
                        <label>
                            "Foto o video que se muestra"
                            <select
                                id=format!("tecla-medio-{index}")
                                on:change:target=move |event| {
                                    change(&|button| button.media = event.target().value());
                                    save();
                                }
                            >
                                <option value="" prop:selected=move || chosen().is_none()>{first}</option>
                                {options}
                            </select>
                        </label>
                        {move || chosen().map(|item| view! { <Thumb item=item scope="s-teclas" /> })}
                    </div>
                }
                .into_any()
            }
            _ => ().into_any(),
        };

        v! {
            <li class="row">
                // Así se ve el botón en la consola, mientras se edita.
                <span class="preview" aria-hidden="true">
                    <span>{move || if label().is_empty() { "Sin nombre".to_string() } else { label() }}</span>
                    {move || (!key().is_empty()).then(|| v! { <kbd>{key_name(&key())}</kbd> })}
                </span>
                <label>
                    "Nombre"
                    <input
                        id=format!("tecla-nombre-{index}")
                        type="text"
                        maxlength=MAX_LABEL.to_string()
                        aria-label=format!("Nombre del botón {}", index + 1)
                        prop:value=label
                        on:input:target=move |event| change(&|button| button.label = event.target().value())
                        on:change=move |_| save()
                    />
                </label>
                <div class="field">
                    "Tecla"
                    <span class="key">
                        <button
                            id=format!("tecla-tecla-{index}")
                            class="choose"
                            class:waiting=is_waiting
                            aria-label=move || {
                                let now = if key().is_empty() { "sin tecla".to_string() } else { key_name(&key()) };
                                format!("Tecla del botón {}: {now}. Tocá para cambiarla", index + 1)
                            }
                            on:click=move |_| {
                                rejected.set(None);
                                waiting.set((!is_waiting()).then_some(index));
                            }
                            on:keydown=on_key
                            on:blur=move |_| {
                                if waiting.get_untracked() == Some(index) {
                                    waiting.set(None);
                                    rejected.set(None);
                                }
                            }
                        >
                            {move || match (is_waiting(), key()) {
                                (true, _) => "Apretá una tecla…".to_string(),
                                (false, key) if key.is_empty() => "Elegir tecla".to_string(),
                                (false, key) => key_name(&key),
                            }}
                        </button>
                        {move || (!key().is_empty() && !is_waiting()).then(|| v! {
                            <button
                                id=format!("tecla-sin-{index}")
                                class="clear"
                                title="Dejarlo sin tecla"
                                aria-label=format!("Dejar sin tecla el botón {}", index + 1)
                                on:click=move |_| set_key(String::new())
                            >
                                "×"
                            </button>
                        })}
                    </span>
                </div>
                <label>
                    "Qué hace"
                    <select
                        id=format!("tecla-accion-{index}")
                        aria-label=format!("Qué hace el botón {}", index + 1)
                        on:change:target=move |event| {
                            if let Ok(action) = serde_json::from_value(json!(event.target().value())) {
                                set_action(action);
                            }
                        }
                    >
                        {actions}
                    </select>
                </label>
                <button
                    id=format!("tecla-borrar-{index}")
                    class="remove"
                    class:live=removing
                    aria-label=move || format!("{} el botón {}", if removing() { "Sí, borrar" } else { "Borrar" }, index + 1)
                    on:click=remove
                    on:blur=move |_| asking.set(None)
                >
                    {move || if removing() { "¿Seguro?" } else { "Borrar" }}
                </button>
                {content}
                {move || (rejected.get() == Some(index)).then(|| v! {
                    <p class="rejected" role="alert">
                        "Esa tecla ya se usa para otra cosa en el programa. Probá con una de F1 a F12, una letra o un número."
                    </p>
                })}
            </li>
        }
    };

    let add = move |_: web_sys::MouseEvent| {
        draft.update(|draft| draft.push(KeyButton::new(KeyAction::Text.short_name(), "", KeyAction::Text)));
        save();
    };
    let restore = move |_: web_sys::MouseEvent| {
        let filled = draft.with_untracked(|draft| draft.iter().any(has_content));
        if filled && asking.get_untracked() != Some(Asking::Factory) {
            return asking.set(Some(Asking::Factory));
        }
        asking.set(None);
        draft.set(default_key_buttons());
        save();
    };

    v! {
        <div class="keys-panel">
            <header>
                <h3>"Botones de salida"</h3>
                <p>
                    "Están debajo del botón Al aire, y también en el celular. Apretar otra vez el mismo saca lo que puso. Las teclas andan con cualquier ventana de CEFLYRICS al frente; las letras y los números, salvo mientras escribís."
                </p>
            </header>
            <ol class="rows" aria-label="Botones de salida">{move || (0..count.get()).map(row).collect_view()}</ol>
            <button id="teclas-agregar" class="add" disabled=is_full on:click=add>
                {move || {
                    if is_full.get() {
                        format!("Entran hasta {MAX_BUTTONS} botones")
                    } else {
                        "+ Agregar un botón".to_string()
                    }
                }}
            </button>
            <footer>
                <span>"Los cambios se guardan solos."</span>
                <button
                    id="teclas-fabrica"
                    class:live=move || asking.get() == Some(Asking::Factory)
                    on:click=restore
                    on:blur=move |_| asking.set(None)
                >
                    {move || {
                        if asking.get() == Some(Asking::Factory) {
                            "¿Seguro? Se borran los tuyos"
                        } else {
                            "Volver a los de fábrica"
                        }
                    }}
                </button>
            </footer>
        </div>
    }
}
