//! El armazón: menú, paneles, vista previa y lo que está al aire.

use ceflyrics_core::api::{AppInfo, OutputInfo, UpdateCheck};
use ceflyrics_core::keys::{KeyAction, KeyButton, default_key_buttons, key_action_to_action, key_name};
use ceflyrics_core::state::{OnAirState, OutputMode, Slide};
use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};

use super::{Console, ItemKind, PreviewItem, Tab};
use crate::bridge::{self, call, window_action};
use crate::common::{Icon, Screen, showing};
use crate::operator::bible::BiblePanel;
use crate::operator::data_request::DataRequest;
use crate::operator::keys::KeysPanel;
use crate::operator::media::MediaPanel;
use crate::operator::shortcuts::ShortcutsPanel;
use crate::operator::songs::SongsPanel;
use crate::operator::styles::StylesPanel;
use crate::operator::timers::TimersPanel;
use crate::operator::title_bar::TitleBar;
use crate::operator::transfer::TransferPanel;
use crate::operator::transmission::TransmissionPanel;
use crate::splash::Splash;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-app", $($t)* } }; }

const THEME_KEY: &str = "cef-theme";

const MENU: [(Tab, &str, &str, &str); 8] = [
    (Tab::Bible, "biblia", "Biblia", "bible"),
    (Tab::Songs, "canciones", "Canciones", "songs"),
    (Tab::Media, "medios", "Medios", "media"),
    (Tab::Shortcuts, "atajos", "Atajos", "star"),
    (Tab::Timers, "temporizadores", "Temporizadores", "timer"),
    (Tab::Text, "texto", "Texto", "text"),
    (Tab::Transmission, "transmision", "Transmisión", "cast"),
    (Tab::Settings, "configuracion", "Configuración", "settings"),
];

const SETTINGS: [(&str, &str, &str, &str); 3] = [
    ("estilos", "Estilos y fuentes", "Cómo se ven las letras y la Biblia", "palette"),
    ("teclas", "Botones de salida", "Nombre, tecla y qué hace cada uno", "keys"),
    ("datos", "Importar y exportar", "Canciones, Biblias y copias de todo", "transfer"),
];

fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}

pub fn mode_of(action: KeyAction) -> Option<OutputMode> {
    match action {
        KeyAction::Wallpaper => Some(OutputMode::Wallpaper),
        KeyAction::Background => Some(OutputMode::Background),
        KeyAction::Black => Some(OutputMode::Black),
        KeyAction::Clear => None,
    }
}

/// Luz de tally, como en una cabina: roja mientras la salida muestra algo.
pub fn is_live(state: &OnAirState) -> bool {
    state.mode != OutputMode::Live || state.slide.is_some() || state.shown_timer.is_some()
}

#[component]
pub fn App() -> impl IntoView {
    let console = Console::new();
    provide_context(console);
    let output = RwSignal::new(None::<OutputInfo>);
    let key_buttons = RwSignal::new(default_key_buttons());
    let settings_tab = RwSignal::new("estilos");

    // Primero se escucha y después se pregunta, así no se pierde un cambio en el medio.
    let show_state = move |state: OnAirState| {
        if state.rev < console.on_air.with_untracked(|current| current.rev) {
            return;
        }
        if state.slide.is_none() {
            console.on_air_key.set(None);
        }
        console.on_air.set(state);
    };
    bridge::on("state", show_state);
    bridge::on("output", move |info: OutputInfo| output.set(Some(info)));
    bridge::on("keys", move |buttons: Vec<KeyButton>| key_buttons.set(buttons));
    bridge::on("shortcuts", move |_: Value| console.load_shortcuts());
    bridge::on("media", move |_: Value| {
        console.load_library();
        console.load_shortcuts();
    });
    spawn_local(async move {
        if let Ok(state) = call("state.get", json!([])).await {
            show_state(state);
        }
        if let Ok(info) = call("output.info", json!([])).await {
            output.set(Some(info));
        }
        bridge::load(key_buttons, "keys.list", json!([])).await;
    });
    console.load_library();
    console.load_shortcuts();

    let light =
        RwSignal::new(storage().and_then(|storage| storage.get_item(THEME_KEY).ok()?).as_deref() == Some("light"));
    Effect::new(move |_| {
        let theme = if light.get() { "light" } else { "dark" };
        if let Some(root) = document().document_element() {
            let _ = root.set_attribute("data-theme", theme);
        }
        // Sin almacenamiento el modo dura hasta cerrar el programa.
        if let Some(storage) = storage() {
            let _ = storage.set_item(THEME_KEY, theme);
        }
    });

    window_event_listener(ev::keydown, move |event| {
        let Some(number) =
            event.key().parse::<usize>().ok().filter(|number| event.ctrl_key() && (1..=9).contains(number))
        else {
            return;
        };
        if let Some(shortcut) = console.shortcuts.with_untracked(|list| list.get(number - 1).cloned()) {
            event.prevent_default();
            console.use_shortcut(&shortcut);
        }
    });

    console.on_home(Tab::Settings, move || settings_tab.set("estilos"));

    // Los paneles se arman la primera vez que se abren y después quedan, para no perder lo que se hacía.
    let opened = RwSignal::new(vec![Tab::Bible]);
    Effect::new(move |_| {
        let tab = console.tab.get();
        if !opened.with_untracked(|opened| opened.contains(&tab)) {
            opened.update(|opened| opened.push(tab));
        }
    });
    let is_open = move |tab: Tab| {
        let open = Memo::new(move |_| opened.with(|opened| opened.contains(&tab)));
        move || open.get()
    };
    let hidden = move |tab: Tab| move || console.tab.get() != tab;

    // Las vistas toman la forma de la pantalla real: lo que se ve acá corta las líneas igual que allá.
    let aspect = Signal::derive(move || {
        output
            .get()
            .filter(|output| output.width > 0 && output.height > 0)
            .map(|output| format!("{} / {}", output.width, output.height))
    });

    let body = RwSignal::new(String::new());
    let title = RwSignal::new(String::new());
    let menu = MENU
        .iter()
        .map(|&(tab, id, label, icon)| {
            v! {
                <button
                    id=format!("tab-{id}")
                    class:active=move || console.tab.get() == tab
                    on:click=move |_| console.open_tab(tab)
                >
                    <Icon name=icon />
                    <span>{label}</span>
                </button>
            }
        })
        .collect_view();
    let sections = SETTINGS
        .iter()
        .map(|&(id, label, hint, icon)| {
            let active = move || settings_tab.get() == id;
            v! {
                <button
                    id=format!("config-{id}")
                    class:active=active
                    aria-current=move || active().then_some("page")
                    on:click=move |_| settings_tab.set(id)
                >
                    <Icon name=icon />
                    <span>
                        <strong>{label}</strong>
                        <small>{hint}</small>
                    </span>
                </button>
            }
        })
        .collect_view();

    v! {
        <Splash />
        <DataRequest />
        <div class="shell">
            <TitleBar aspect=aspect />
            <div class="app">
                <nav class="menu" aria-label="Menú principal">
                    // Sin barra arriba del menú, la ventana se arrastra desde el logo.
                    <h1 class="logo" data-arrastrar=""><span>"Ceflyrics"</span></h1>
                    {menu}
                    <button
                        id="btn-tema"
                        class="theme"
                        aria-label=move || if light.get() { "Pasar a modo oscuro" } else { "Pasar a modo claro" }
                        title=move || if light.get() { "Modo oscuro" } else { "Modo claro" }
                        on:click=move |_| light.update(|light| *light = !*light)
                    >
                        {move || if light.get() { "☾" } else { "☀" }}
                    </button>
                </nav>

                // Configuración y Transmisión no proyectan nada: usan todo el ancho, sin los monitores.
                <main class:wide=move || matches!(console.tab.get(), Tab::Settings | Tab::Transmission)>
                    <section class="card work">
                        <div class="pane" hidden=hidden(Tab::Bible)><BiblePanel /></div>
                        <div class="pane" hidden=hidden(Tab::Songs)>
                            <Show when=is_open(Tab::Songs)><SongsPanel /></Show>
                        </div>
                        <div class="pane" hidden=hidden(Tab::Media)>
                            <Show when=is_open(Tab::Media)><MediaPanel /></Show>
                        </div>
                        <div class="pane" hidden=hidden(Tab::Shortcuts)>
                            <Show when=is_open(Tab::Shortcuts)><ShortcutsPanel /></Show>
                        </div>
                        <div class="pane" hidden=hidden(Tab::Timers)>
                            <Show when=is_open(Tab::Timers)><TimersPanel /></Show>
                        </div>
                        <div class="pane settings" hidden=hidden(Tab::Settings)>
                            <nav class="settings-nav" aria-label="Secciones de Configuración">
                                <h2>"Configuración"</h2>
                                {sections}
                                <button id="btn-pantalla-completa" class="fullscreen" on:click=move |_| window_action("fullscreen")>
                                    <Icon name="fullscreen" />
                                    <span>"Pantalla completa"</span>
                                    <kbd>"F11"</kbd>
                                </button>
                            </nav>
                            <div class="settings-body">
                                <Show when=is_open(Tab::Settings)>
                                    {move || match settings_tab.get() {
                                        "estilos" => view! { <StylesPanel /> }.into_any(),
                                        "teclas" => view! { <KeysPanel buttons=key_buttons /> }.into_any(),
                                        _ => view! { <TransferPanel /> }.into_any(),
                                    }}
                                </Show>
                            </div>
                        </div>
                        <div class="pane" hidden=hidden(Tab::Transmission)>
                            <Show when=is_open(Tab::Transmission)><TransmissionPanel /></Show>
                        </div>
                        <div class="pane text-pane" hidden=hidden(Tab::Text)>
                            <textarea id="cuerpo" rows="8" placeholder="Texto a proyectar" bind:value=body></textarea>
                            <input id="titulo" type="text" placeholder="Referencia o título" bind:value=title />
                            <div>
                                <button
                                    id="btn-mostrar"
                                    class="primary"
                                    disabled=move || body.with(|body| body.trim().is_empty())
                                    on:click=move |_| {
                                        let slide = Slide { body: body.get_untracked(), title: title.get_untracked(), theme: None, media: None };
                                        console.show_preview(PreviewItem { kind: ItemKind::Text, key: None, slide });
                                    }
                                >
                                    "A vista previa"
                                </button>
                            </div>
                        </div>
                    </section>
                    <Monitors output=output key_buttons=key_buttons aspect=aspect />
                </main>
            </div>
        </div>
    }
}

#[component]
fn Monitors(
    output: RwSignal<Option<OutputInfo>>,
    key_buttons: RwSignal<Vec<KeyButton>>,
    aspect: Signal<Option<String>>,
) -> impl IntoView {
    let console = expect_context::<Console>();
    let preview = Signal::derive(move || showing(console.preview.get().map(|item| console.with_theme(&item))));
    let has_preview = Memo::new(move |_| console.preview.with(Option::is_some));
    let live = Memo::new(move |_| console.on_air.with(is_live));
    let is_open = move || output.get().is_some_and(|output| output.open);
    let label = move || match output.get() {
        Some(output) if output.open && output.fullscreen => "Salida en el segundo monitor",
        Some(output) if output.open => "Salida en ventana",
        _ => "Salida cerrada",
    };

    let buttons = move || {
        let buttons = key_buttons.get();
        // El primero que quita lo que está al aire conserva el id de siempre.
        let clear = buttons.iter().position(|button| button.action == KeyAction::Clear);
        buttons
            .into_iter()
            .enumerate()
            .map(|(index, KeyButton { label, key, action })| {
                let id = if Some(index) == clear { "btn-limpiar".to_string() } else { format!("btn-modo-{index}") };
                v! {
                    <button
                        id=id
                        class:primary=move || mode_of(action) == Some(console.on_air.with(|state| state.mode))
                        on:click=move |_| bridge::dispatch(&key_action_to_action(action))
                    >
                        {label}
                        {(!key.is_empty()).then(|| v! { <kbd>{key_name(&key)}</kbd> })}
                    </button>
                }
            })
            .collect_view()
    };

    v! {
        <aside>
            <section class="monitor">
                <h2>"Vista previa"</h2>
                <div class="tally preview" class:lit=has_preview>
                    <Screen id="vista-previa" aspect=aspect state=preview />
                </div>
            </section>

            <button
                id="btn-aire"
                class="live take"
                disabled=move || !has_preview.get()
                on:click=move |_| {
                    if let Some(item) = console.preview.get_untracked() {
                        console.send_to_air(item);
                    }
                }
            >
                "Al aire"
            </button>

            <section class="monitor">
                <h2 class:on=live>"Al aire"</h2>
                <div class="tally" class:lit=live>
                    <Screen id="vista-aire" aspect=aspect state=console.on_air />
                </div>
                <div class="modes">{buttons}</div>
            </section>

            <div class="status">
                <span>
                    <span id="estado-salida">{label}</span>
                    {move || {
                        output.get().filter(|output| output.open).map(|output| {
                            v! { <span id="salida-resolucion">{format!("{} × {}", output.width, output.height)}</span> }
                        })
                    }}
                </span>
                <button id="btn-salida" on:click=move |_| bridge::send("output.toggle", json!([]))>
                    {move || if is_open() { "Cerrar salida" } else { "Abrir salida" }}
                </button>
            </div>
            <Version />
        </aside>
    }
}

#[component]
fn Version() -> impl IntoView {
    let info = RwSignal::new(None::<AppInfo>);
    let status = RwSignal::new("");
    let downloading = RwSignal::new(None::<f64>);
    bridge::on("update-progress", move |percent: Option<f64>| downloading.set(percent));
    spawn_local(async move { info.set(call("app.info", json!([])).await.ok()) });

    let check = move |_| {
        status.set("Buscando…");
        spawn_local(async move {
            let result = call("app.check-updates", json!([])).await.unwrap_or(UpdateCheck::Error);
            status.set(match result {
                UpdateCheck::Available => "Hay una versión nueva",
                UpdateCheck::Latest => "Ya tenés la última versión",
                UpdateCheck::Error => "No se pudo consultar GitHub; revisá internet",
                UpdateCheck::Dev => "Solo se actualiza la app instalada",
            });
        });
    };
    let is_downloading = Memo::new(move |_| downloading.with(Option::is_some));
    let percent = move || downloading.get().unwrap_or(0.0);

    move || {
        info.get().map(|info| {
            v! {
                <small class="version">
                    {format!("Versión {} ", info.version)}
                    {move || {
                        if is_downloading.get() {
                            v! {
                                <span id="descarga-actualizacion">
                                    {move || format!("Descargando actualización… {} %", percent().floor())}
                                </span>
                                <span class="update-bar" role="progressbar" aria-valuenow=move || percent().floor().to_string()>
                                    <span style:width=move || format!("{}%", percent())></span>
                                </span>
                            }
                                .into_any()
                        } else {
                            v! {
                                "· "
                                <button id="btn-actualizar" disabled=move || status.get() == "Buscando…" on:click=check>
                                    "Buscar actualizaciones"
                                </button>
                                {move || {
                                    let status = status.get();
                                    (!status.is_empty()).then(|| v! { <span id="estado-actualizacion">{status}</span> })
                                }}
                            }
                                .into_any()
                        }
                    }}
                </small>
            }
        })
    }
}
