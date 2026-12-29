//! El armazón: la pantalla al aire en el centro y, alrededor, el panel, la vista previa, las
//! diapositivas y el menú. Cada parte se agranda, se achica y se oculta.

use ceflyrics_core::api::{AppInfo, OutputInfo, UpdateCheck};
use ceflyrics_core::keys::{KeyAction, KeyButton, default_key_buttons, key_action_to_action, key_name};
use ceflyrics_core::state::{OnAirState, OutputMode, Slide};
use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::JsCast;
use serde_json::{Value, json};

use super::film::{Film, follow_preview};
use super::layout::{Layout, Part};
use super::{Console, ItemKind, PreviewItem, SearchState, Tab, reference_of};
use crate::bridge::{self, call, window_action};
use crate::common::{Icon, Screen, paint_room, showing};
use crate::operator::bible::{Bible, BiblePanel, VersionPicker};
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

fn window_size() -> (f64, f64) {
    let size = |value: Result<wasm_bindgen::JsValue, _>| value.ok().and_then(|value| value.as_f64()).unwrap_or(0.0);
    (size(window().inner_width()), size(window().inner_height()))
}

fn is_inside(event: &web_sys::Event, selector: &str) -> bool {
    let target = event.target().and_then(|target| target.dyn_into::<web_sys::Element>().ok());
    target.is_some_and(|target| target.closest(selector).ok().flatten().is_some())
}

/// Luz de tally, como en una cabina: roja mientras la salida muestra algo.
pub fn is_live(state: &OnAirState) -> bool {
    state.mode != OutputMode::Live || state.slide.is_some() || state.shown_timer.is_some()
}

#[component]
pub fn App() -> impl IntoView {
    let console = Console::new();
    provide_context(console);
    let bible = Bible::new(console);
    provide_context(bible);
    follow_preview(console);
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
    bridge::on("songs-search", move |folders: u32| {
        // El último aviso puede llegar después del resultado.
        if matches!(console.song_search.get_untracked(), SearchState::Running(_)) {
            console.song_search.set(SearchState::Running(folders));
        }
    });
    bridge::on("shortcuts", move |_: Value| console.load_shortcuts());
    bridge::on("timers", move |_: Value| console.load_timers());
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
    console.load_timers();
    let with_windows = RwSignal::new(false);
    let auto_output = RwSignal::new(false);
    spawn_local(bridge::load(with_windows, "startup.get", json!([])));
    spawn_local(bridge::load(auto_output, "output.auto", json!([])));
    let switch = |id: &'static str, label, hint: &'static str, value: RwSignal<bool>, [get, set]: [&'static str; 2]| {
        v! {
            <label class="tint" title=hint>
                <input
                    id=id
                    type="checkbox"
                    prop:checked=value
                    on:change:target=move |event| {
                        let on = event.target().checked();
                        value.set(on);
                        spawn_local(async move {
                            // Si no se pudo, la casilla vuelve a lo que quedó.
                            if call::<()>(set, json!([on])).await.is_err() {
                                bridge::load(value, get, json!([])).await;
                            }
                        });
                    }
                />
                {label}
            </label>
        }
    };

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

    let layout = console.layout;
    // Hasta leer lo guardado no se escribe: si no, lo de fábrica lo pisaría.
    let loaded = RwSignal::new(false);
    spawn_local(async move {
        if let Ok(Some(saved)) = call::<Option<Layout>>("layout.get", json!([])).await {
            layout.set(saved);
        }
        loaded.set(true);
    });
    // Mientras se arrastra no se guarda: recién al soltar.
    let dragging = RwSignal::new(false);
    Effect::new(move |before: Option<Option<Layout>>| {
        if !loaded.get() || dragging.get() {
            return before.flatten();
        }
        let now = layout.get();
        // La primera es la que se acaba de leer.
        if before.flatten().is_some_and(|before| before != now) {
            bridge::send("layout.save", json!([now]));
        }
        Some(now)
    });
    let size = RwSignal::new(window_size());
    window_event_listener(ev::resize, move |_| size.set(window_size()));
    let is_bare = Memo::new(move |_| layout.with(Layout::is_bare));
    // Con todo oculto, la primera Esc devuelve los menús y no toca la salida (ver teclas.js).
    Effect::new(move |_| {
        if let Some(root) = document().document_element() {
            let _ = root.toggle_attribute_with_force("data-solo-pantalla", is_bare.get());
        }
    });
    window_event_listener(ev::Custom::<web_sys::Event>::new("cef-mostrar-todo"), move |_| {
        layout.update(|layout| layout.toggle_bare());
    });

    // Configuración y Transmisión se usan solas: el panel ocupa la ventana y no se ve la pantalla.
    let whole = Memo::new(move |_| {
        matches!(console.tab.get(), Tab::Settings | Tab::Transmission) && layout.with(|layout| layout.open)
    });

    window_event_listener(ev::keydown, move |event| {
        let is_plain = !event.ctrl_key() && !event.alt_key() && !event.meta_key() && !event.default_prevented();
        if is_plain && !is_inside(&event, "input, select, textarea") {
            match event.key().as_str() {
                "m" | "M" if !event.repeat() => return layout.update(|layout| layout.toggle_bare()),
                "g" | "G" if !event.repeat() => return console.toggle_previewed(),
                "/" => {
                    event.prevent_default();
                    layout.update(|layout| layout.top = true);
                    return request_animation_frame(move || bible.focus_search());
                }
                // Las listas de versículos y diapositivas tienen sus propias flechas.
                // Sin la pantalla a la vista no se cambia lo que está al aire.
                key @ ("ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown")
                    if (is_bare.get_untracked() || matches!(key, "ArrowLeft" | "ArrowRight"))
                        && !whole.get_untracked()
                        && !is_inside(&event, "ol[tabindex], [role=separator]") =>
                {
                    event.prevent_default();
                    return console.step(matches!(key, "ArrowRight" | "ArrowDown"));
                }
                _ => {}
            }
        }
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
                    on:click=move |_| {
                        // Con el panel oculto, el primer toque solo lo vuelve a mostrar.
                        if layout.with_untracked(|layout| layout.open) {
                            console.open_tab(tab);
                        } else {
                            console.show_tab(tab);
                        }
                    }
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

    let tint = Memo::new(move |_| layout.with(|layout| layout.tint));
    let bible_theme = move || console.theme(&console.assignment.with(|assignment| assignment.bible.clone()));
    let glow = paint_room(console.on_air.into(), tint.into(), bible_theme);
    let glow = move || glow.get().map(|url| v! { <img class="glow" src=url alt="" /> });

    let shown = move |part: Part| layout.with(|layout| layout.shown(part, size.get()));
    let px = |value: f64| format!("{value}px");
    let film_width = Memo::new(move |_| shown(Part::Film));
    let title_of = move || match console.tab.get() {
        Tab::Bible if bible.is_searching() => "Resultados",
        tab => MENU.iter().find(|(id, ..)| *id == tab).map_or("", |(_, _, label, _)| label),
    };

    v! {
        <Splash />
        <DataRequest />
        <div
            class="shell"
            class:dragging=dragging
            class:whole=whole
            style=("--pw", move || px(shown(Part::Panel)))
            style=("--sw", move || px(shown(Part::Side)))
            style=("--fw", move || px(film_width.get()))
            style=("--forma", move || aspect.get().unwrap_or_else(|| "16 / 9".into()))
        >
            {glow}
            <TitleBar aspect=aspect light=light />

            <main class="drawer" hidden=move || !layout.with(|layout| layout.open)>
                    <div class="drawer-head">
                        <h2>{title_of}</h2>
                        <Show when=move || console.tab.get() == Tab::Bible><VersionPicker /></Show>
                        <button
                            id="btn-ocultar-panel"
                            class="quiet"
                            title="Oculta el panel. Vuelve al tocar cualquier menú"
                            on:click=move |_| layout.update(|layout| layout.open = false)
                        >
                            <Icon name="close" />
                            "Ocultar"
                        </button>
                    </div>
                    <section class="work">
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
                                <label class="tint" title="El fondo de la consola toma el color de lo que está al aire">
                                    <input
                                        id="sala-color"
                                        type="checkbox"
                                        prop:checked=tint
                                        on:change:target=move |event| {
                                            let tint = event.target().checked();
                                            layout.update(|layout| layout.tint = tint);
                                        }
                                    />
                                    "Color de la sala"
                                </label>
                                {switch(
                                    "abrir-con-windows",
                                    "Abrir con Windows",
                                    "CEFLYRICS se abre solo al prender la PC",
                                    with_windows,
                                    ["startup.get", "startup.set"],
                                )}
                                {switch(
                                    "salida-sola",
                                    "Segundo monitor",
                                    "La salida se abre sola en el segundo monitor. Apagado, se abre con el botón Abrir salida",
                                    auto_output,
                                    ["output.auto", "output.auto-save"],
                                )}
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
            </main>

            <OnAir aspect=aspect />
            <Side output=output key_buttons=key_buttons aspect=aspect />
            <Film width=film_width />

            <Grip class="grip-panel" label="Ancho del panel" part=Part::Panel size=size dragging=dragging />
            <Grip class="grip-side" label="Ancho de la vista previa" part=Part::Side size=size dragging=dragging />
            <Grip class="grip-film" label="Alto de las diapositivas" part=Part::Film size=size dragging=dragging />

            <nav class="menu" aria-label="Menú principal" hidden=move || !layout.with(|layout| layout.menu)>
                {menu}
                <button
                    id="btn-ocultar-menu"
                    aria-label="Ocultar el menú"
                    title="Ocultar el menú"
                    on:click=move |_| layout.update(|layout| layout.menu = false)
                >
                    <Icon name="down" />
                </button>
            </nav>
            <div class="slim" hidden=move || layout.with(|layout| layout.menu)>
                <button id="btn-mostrar-menu" on:click=move |_| layout.update(|layout| layout.menu = true)>
                    <Icon name="up" />
                    "Menú"
                </button>
            </div>
        </div>
    }
}

/// La orilla de una parte: se arrastra, o se mueve con las flechas. Doble clic: el tamaño de fábrica.
#[component]
fn Grip(
    class: &'static str,
    label: &'static str,
    part: Part,
    size: RwSignal<(f64, f64)>,
    dragging: RwSignal<bool>,
) -> impl IntoView {
    let layout = expect_context::<Console>().layout;
    let start = StoredValue::new(None::<(f64, f64, f64)>);
    let now = move || layout.with(|layout| layout.shown(part, size.get()));
    let max = move || layout.with(|layout| layout.limits(part, size.get()).1).round();
    let stop = move |_| {
        start.set_value(None);
        dragging.set(false);
    };
    v! {
        <div
            class=format!("grip {class}")
            role="separator"
            tabindex="0"
            aria-orientation=if class == "grip-film" { "horizontal" } else { "vertical" }
            aria-label=label
            aria-valuenow=move || now().to_string()
            aria-valuemin="0"
            aria-valuemax=move || max().to_string()
            title="Arrastrá para cambiar el tamaño. Doble clic: tamaño original"
            on:pointerdown=move |event| {
                if event.button() != 0 {
                    return;
                }
                let grip = event.current_target().and_then(|target| target.dyn_into::<web_sys::Element>().ok());
                if let Some(grip) = grip {
                    let _ = grip.set_pointer_capture(event.pointer_id());
                }
                start.set_value(Some((event.client_x().into(), event.client_y().into(), untrack(now))));
                dragging.set(true);
            }
            on:pointermove=move |event| {
                let Some((x, y, value)) = start.get_value() else { return };
                let (dx, dy) = (f64::from(event.client_x()) - x, f64::from(event.client_y()) - y);
                let change = match part {
                    Part::Panel => dx,
                    Part::Side => -dx,
                    Part::Film => -dy * 16.0 / 9.0,
                };
                layout.update(|layout| layout.resize(part, value + change, size.get_untracked()));
            }
            on:pointerup=stop
            on:pointercancel=stop
            on:dblclick=move |_| layout.update(|layout| layout.reset(part))
            on:keydown=move |event| {
                let grow = match event.key().as_str() {
                    "Home" => {
                        event.prevent_default();
                        return layout.update(|layout| layout.reset(part));
                    }
                    "ArrowUp" => true,
                    "ArrowDown" => false,
                    // La columna de la vista previa crece hacia la izquierda.
                    "ArrowRight" => part != Part::Side,
                    "ArrowLeft" => part == Part::Side,
                    _ => return,
                };
                event.prevent_default();
                layout.update(|layout| layout.nudge(part, grow, size.get_untracked()));
            }
        ></div>
    }
}

/// Cómo se llama lo que muestra una diapositiva: su título o, si no tiene, el primer renglón.
fn slide_name(slide: Option<&Slide>) -> String {
    slide
        .map(|slide| if slide.title.is_empty() { slide.body.lines().next().unwrap_or("") } else { &slide.title })
        .unwrap_or("")
        .to_string()
}

#[component]
fn OnAir(aspect: Signal<Option<String>>) -> impl IntoView {
    let console = expect_context::<Console>();
    let live = Memo::new(move |_| console.on_air.with(is_live));
    let name = move || {
        console.on_air.with(|state| match state.mode {
            OutputMode::Wallpaper => "Wallpaper".into(),
            OutputMode::Background => "Solo el fondo".into(),
            OutputMode::Black => "Pantalla en negro".into(),
            OutputMode::Live => slide_name(state.slide.as_ref()),
        })
    };
    v! {
        <section class="stage">
            <div class="monitor">
                <div class="caption">
                    <h2 class:on=live>"Al aire"</h2>
                    <span>{name}</span>
                </div>
                <Screen id="vista-aire" aspect=aspect state=console.on_air />
            </div>
        </section>
    }
}

#[component]
fn Side(
    output: RwSignal<Option<OutputInfo>>,
    key_buttons: RwSignal<Vec<KeyButton>>,
    aspect: Signal<Option<String>>,
) -> impl IntoView {
    let console = expect_context::<Console>();
    let preview = Signal::derive(move || showing(console.preview.get().map(|item| console.with_theme(&item))));
    let has_preview = Memo::new(move |_| console.preview.with(Option::is_some));
    let name = move || console.preview.with(|item| slide_name(item.as_ref().map(|item| &item.slide)));
    let is_open = move || output.get().is_some_and(|output| output.open);
    let label = move || match output.get() {
        Some(output) if output.open && output.fullscreen => "Salida en el segundo monitor",
        Some(output) if output.open => "Salida en ventana",
        _ => "Salida cerrada",
    };
    let reference = Memo::new(move |_| console.preview.with(|item| reference_of(item.as_ref()?)));
    let is_saved =
        Memo::new(move |_| reference.with(|reference| reference.as_ref().is_some_and(|it| console.is_saved(it))));
    let save_label = move || if is_saved.get() { "Quitar de atajos (G)" } else { "Guardar en atajos (G)" };
    let step = move |forward: bool, id: &'static str, label: &'static str, icon: &'static str| {
        let can = Memo::new(move |_| console.next_index(forward).is_some());
        v! {
            <button id=id class="step" aria-label=label title=label disabled=move || !can.get() on:click=move |_| console.step(forward)>
                <Icon name=icon />
            </button>
        }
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
        <aside hidden=move || console.layout.with(|layout| layout.side == 0.0)>
            <div class="monitor">
                <div class="caption">
                    <h2>"Vista previa"</h2>
                    <span>{name}</span>
                </div>
                <Screen id="vista-previa" aspect=aspect state=preview />
            </div>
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
            <div class="steps">
                {step(false, "btn-anterior", "Anterior (←)", "previous")}
                <button
                    id="btn-guardar-atajo"
                    class="step save"
                    class:on=is_saved
                    aria-pressed=move || is_saved.get().to_string()
                    title=save_label
                    disabled=move || reference.with(Option::is_none)
                    on:click=move |_| console.toggle_previewed()
                >
                    <Icon name="star" />
                    {move || if is_saved.get() { "En atajos" } else { "A atajos" }}
                </button>
                {step(true, "btn-siguiente", "Siguiente (→)", "next")}
            </div>
            <div class="modes">{buttons}</div>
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
