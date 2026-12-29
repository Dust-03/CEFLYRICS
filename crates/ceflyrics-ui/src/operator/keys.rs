use ceflyrics_core::keys::{KEY_ACTIONS, KeyAction, KeyButton, MAX_LABEL, default_key_buttons, free_keys, key_name};
use leptos::prelude::*;
use serde_json::json;

use crate::bridge;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-teclas", $($t)* } }; }

/// Se guarda al salir de cada campo, y los botones vuelven corregidos por el programa.
#[component]
pub fn KeysPanel(buttons: RwSignal<Vec<KeyButton>>) -> impl IntoView {
    let draft = RwSignal::new(Vec::<KeyButton>::new());
    // Cada guardado vuelve una vez. Con otro en camino no se aplica: pisaría lo recién elegido.
    let pending = StoredValue::new(0_u32);
    Effect::new(move |_| {
        let buttons = buttons.get();
        pending.update_value(|pending| *pending = pending.saturating_sub(1));
        if pending.get_value() == 0 {
            draft.set(buttons);
        }
    });
    let save = move || {
        pending.update_value(|pending| *pending += 1);
        bridge::send("keys.save", json!([draft.get_untracked()]));
    };
    let count = Memo::new(move |_| draft.with(Vec::len));
    let field = move |index: usize| Memo::new(move |_| draft.with(|draft| draft.get(index).cloned()));

    let row = move |index: usize| {
        let button = field(index);
        let label = move || button.get().map(|button| button.label).unwrap_or_default();
        let key = move || button.get().map(|button| button.key).unwrap_or_default();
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
        let set_action = move |action: KeyAction| {
            draft.update(|draft| draft[index].action = action);
            save();
        };
        let keys = free_keys()
            .into_iter()
            .map(|name| v! { <option value=name prop:selected=move || key() == name>{key_name(name)}</option> })
            .collect_view();
        let actions = KEY_ACTIONS
            .iter()
            .map(|&(action, name)| {
                let selected = move || button.get().is_some_and(|button| button.action == action);
                let value = json!(action).as_str().map(String::from);
                v! { <option value=value prop:selected=selected>{name}</option> }
            })
            .collect_view();
        v! {
            <li class="row">
                // Así se ve el botón en la consola, mientras se edita.
                <span class="preview" aria-hidden="true">
                    {move || if label().is_empty() { "Sin nombre".to_string() } else { label() }}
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
                        on:input:target=move |event| draft.update(|draft| draft[index].label = event.target().value())
                        on:change=move |_| save()
                    />
                </label>
                <label>
                    "Tecla"
                    <select
                        id=format!("tecla-tecla-{index}")
                        aria-label=format!("Tecla del botón {}", index + 1)
                        on:change:target=move |event| set_key(event.target().value())
                    >
                        <option value="" prop:selected=move || key().is_empty()>"Sin tecla"</option>
                        {keys}
                    </select>
                </label>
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
            </li>
        }
    };

    v! {
        <div class="keys-panel">
            <header>
                <h3>"Botones de salida"</h3>
                <p>
                    "Son los cuatro botones debajo del botón Al aire. Sus teclas andan con cualquier ventana de CEFLYRICS al frente, también la salida."
                </p>
            </header>
            <ol class="rows" aria-label="Botones de salida">{move || (0..count.get()).map(row).collect_view()}</ol>
            <footer>
                <span>"Los cambios se guardan solos."</span>
                <button
                    id="teclas-fabrica"
                    on:click=move |_| {
                        draft.set(default_key_buttons());
                        save();
                    }
                >
                    "Volver a los de fábrica"
                </button>
            </footer>
        </div>
    }
}
