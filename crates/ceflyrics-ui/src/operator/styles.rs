use ceflyrics_core::api::{MediaItem, ThemeAssignment};
use ceflyrics_core::state::{MediaKind, Slide};
use ceflyrics_core::theme::{BACKGROUNDS, Background, FONTS, Theme, ThemeEntry, WEIGHTS, default_theme};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};

use super::{Console, REMOVE_FAILED, Tab};
use crate::bridge::{self, call};
use crate::common::{Screen, Thumb, showing};

macro_rules! v { ($($t:tt)*) => { view! { class = "s-estilos", $($t)* } }; }

const SAMPLE: &str = "Jehová es mi pastor;\nnada me faltará.";

fn sample(title: &str, theme: Theme) -> Slide {
    Slide { body: SAMPLE.into(), title: title.into(), theme: Some(theme), media: None }
}

fn media_background(item: &MediaItem) -> Background {
    let (url, thumb) = (item.url.clone(), item.thumb.clone());
    match item.kind {
        MediaKind::Image => Background::Image { url, thumb },
        MediaKind::Video => Background::Video { url, thumb },
    }
}

// La miniatura no cuenta: el mismo medio puede tenerla o no.
fn same_background(one: &Background, other: &Background) -> bool {
    use Background::{Css, Image, Video};
    match (one, other) {
        (Css { value: one }, Css { value: other }) => one == other,
        (Image { url: one, .. }, Image { url: other, .. }) | (Video { url: one, .. }, Video { url: other, .. }) => {
            one == other
        }
        _ => false,
    }
}

#[component]
pub fn StylesPanel() -> impl IntoView {
    let console = expect_context::<Console>();
    let Console { themes, assignment, media, .. } = console;
    let current = RwSignal::new(None::<ThemeEntry>);
    let draft = RwSignal::new(None::<Theme>);
    let name = RwSignal::new(String::new());
    let error = RwSignal::new(String::new());
    let for_bible = RwSignal::new(true);
    let go_home = move || {
        current.set(None);
        draft.set(None);
        error.set(String::new());
    };
    console.on_home(Tab::Settings, go_home);

    let choose = move |entry: ThemeEntry| {
        name.set(if entry.factory { format!("{} (mío)", entry.name) } else { entry.name.clone() });
        draft.set(Some(entry.theme.clone()));
        current.set(Some(entry));
        error.set(String::new());
    };
    // Un estilo en blanco: siempre se puede empezar de cero, aunque no quede ninguno.
    let create = move |_| {
        current.set(None);
        draft.set(Some(default_theme()));
        name.set("Estilo nuevo".into());
        error.set(String::new());
    };
    let assign = move |bible: bool, id: String| {
        let now = assignment.get_untracked();
        if bible { ThemeAssignment { bible: id, ..now } } else { ThemeAssignment { song: id, ..now } }
    };
    let assign_now = move |bible: bool, id: String| {
        // Ya, sin esperar la respuesta: lo que se mande al aire enseguida tiene que salir con este estilo.
        let chosen = assign(bible, id);
        bridge::set_now(assignment, chosen.clone());
        bridge::send("themes.assign", json!([chosen]));
        console.load_library();
    };
    let save = move |_| {
        let Some(theme) = draft.get_untracked() else { return };
        spawn_local(async move {
            let bible = for_bible.get_untracked();
            // Uno de fábrica, o que también usa lo otro, no se pisa: se guarda como nuevo.
            let own = current.get_untracked().filter(|entry| {
                let shared =
                    assignment.with_untracked(|now| if bible { now.song == entry.id } else { now.bible == entry.id });
                !entry.factory && !shared
            });
            let title = name.get_untracked();
            let input = json!({ "id": own.map(|entry| entry.id), "name": title, "theme": theme });
            let saved = match call::<String>("themes.save", json!([input])).await {
                Ok(id) => call::<Value>("themes.assign", json!([assign(bible, id.clone())])).await.map(|_| id),
                Err(message) => Err(message),
            };
            match saved {
                Ok(id) => {
                    console.load_library();
                    current.set(Some(ThemeEntry { id, name: title, theme, factory: false }));
                    error.set(String::new());
                }
                Err(message) => error.set(message),
            }
        });
    };
    let remove = move |_| {
        let Some(entry) = current.get_untracked() else { return };
        spawn_local(async move {
            match call::<Value>("themes.remove", json!([entry.id])).await {
                Ok(_) => {
                    go_home();
                    console.load_library();
                }
                Err(_) => error.set(REMOVE_FAILED.into()),
            }
        });
    };

    let cards = move || {
        let use_button = move |id: String, bible: bool| {
            let used = {
                let id = id.clone();
                move || assignment.with(|now| if bible { now.bible == id } else { now.song == id })
            };
            let pressed = used.clone();
            let checked = used.clone();
            let label = if bible { "Biblia" } else { "Canciones" };
            let (for_songs, for_verses) = if bible { (None, Some(id.clone())) } else { (Some(id.clone()), None) };
            v! {
                <button
                    class:primary=used
                    data-usar-canciones=for_songs
                    data-usar-biblia=for_verses
                    aria-pressed=move || pressed().to_string()
                    on:click=move |_| assign_now(bible, id.clone())
                >
                    {move || if checked() { "✓ " } else { "" }}
                    {label}
                </button>
            }
        };
        themes
            .get()
            .into_iter()
            .map(|entry| {
                let id = entry.id.clone();
                let state = showing(Some(sample(&entry.name, entry.theme.clone())));
                v! {
                    <div class="theme" class:active=move || current.with(|current| current.as_ref().is_some_and(|now| now.id == id))>
                        <button class="pick" aria-label=format!("Editar {}", entry.name) on:click={
                            let entry = entry.clone();
                            move |_| choose(entry.clone())
                        }>
                            <Screen id=format!("estilo-{}", entry.id) state=Signal::stored(state) />
                        </button>
                        <div class="uses">{use_button(entry.id.clone(), false)}{use_button(entry.id.clone(), true)}</div>
                    </div>
                }
            })
            .collect_view()
    };
    let has_draft = Memo::new(move |_| draft.with(Option::is_some));

    v! {
        <div class="panel">
            <div class="themes" id="estilos">
                {cards}
                <button id="estilo-nuevo" class="new" on:click=create>
                    <span aria-hidden="true">"+"</span>
                    " Nuevo estilo"
                </button>
                {move || themes.with(Vec::is_empty).then(|| v! {
                    <p class="hint empty">
                        "No queda ningún estilo: lo proyectado sale con letra blanca sobre el fondo Noche hasta que crees uno."
                    </p>
                })}
            </div>

            <div class="editor">
                <label>
                    "Editar estilo para "
                    <select id="estilo-destino" on:change:target=move |event| for_bible.set(event.target().value() == "bible")>
                        <option value="bible">"Biblia"</option>
                        <option value="song">"Canciones"</option>
                    </select>
                </label>
                <p class="hint">
                    {move || format!("Al guardar, el estilo se aplica sólo a {}.", if for_bible.get() { "la Biblia" } else { "las canciones" })}
                </p>
                {move || {
                    if has_draft.get() {
                        v! {
                            <Fields draft=draft media=media />
                            <input id="estilo-nombre" type="text" placeholder="Nombre del estilo" bind:value=name />
                            {move || {
                                let error = error.get();
                                (!error.is_empty()).then(|| v! { <p class="error">{error}</p> })
                            }}
                            <div class="actions">
                                <button id="estilo-guardar" class="primary" on:click=save>
                                    {move || {
                                        let factory = current.with(|entry| entry.as_ref().is_some_and(|entry| entry.factory));
                                        if factory { "Guardar como nuevo" } else { "Guardar" }
                                    }}
                                </button>
                                {move || {
                                    current.with(Option::is_some).then(|| {
                                        v! { <button id="estilo-borrar" on:click=remove>"Borrar"</button> }
                                    })
                                }}
                            </div>
                        }
                            .into_any()
                    } else {
                        v! { <p class="hint center">"Tocá un estilo para cambiar su fuente, colores o fondo."</p> }.into_any()
                    }
                }}
            </div>
        </div>
    }
}

/// Los campos del estilo que se está editando.
#[component]
fn Fields(draft: RwSignal<Option<Theme>>, media: RwSignal<Vec<MediaItem>>) -> impl IntoView {
    let theme = Memo::new(move |_| draft.get().unwrap_or_else(default_theme));
    let set = move |change: &dyn Fn(&mut Theme)| {
        draft.update(|draft| {
            if let Some(theme) = draft {
                change(theme);
            }
        });
    };
    let range = move |id: &'static str,
                      limits: (&'static str, &'static str, &'static str),
                      read: fn(&Theme) -> f64,
                      write: fn(&mut Theme, f64)| {
        v! {
            <input
                id=id
                type="range"
                min=limits.0
                max=limits.1
                step=limits.2
                prop:value=move || theme.with(read).to_string()
                on:input:target=move |event| {
                    if let Ok(value) = event.target().value().parse::<f64>() {
                        set(&|theme| write(theme, value));
                    }
                }
            />
        }
    };
    let check = move |id: Option<&'static str>, read: fn(&Theme) -> bool, write: fn(&mut Theme, bool)| {
        v! {
            <input
                id=id
                type="checkbox"
                prop:checked=move || theme.with(read)
                on:change:target=move |event| set(&|theme| write(theme, event.target().checked()))
            />
        }
    };
    let percent = |value: f64| (value * 100.0).round();
    let has_outline = Memo::new(move |_| theme.with(|theme| theme.outline_color.is_some()));

    let fonts = FONTS
        .iter()
        .map(|font| {
            let selected = move || theme.with(|theme| theme.font == font.id);
            v! { <option value=font.id style:font-family=font.css prop:selected=selected>{font.name}</option> }
        })
        .collect_view();
    let weights = WEIGHTS
        .iter()
        .map(|&(value, name)| {
            let selected = move || theme.with(|theme| theme.weight == value);
            v! { <option value=value.to_string() prop:selected=selected>{name}</option> }
        })
        .collect_view();
    let swatches = BACKGROUNDS
        .iter()
        .map(|item| {
            let background = StoredValue::new(Background::Css { value: item.value.into() });
            let active =
                move || theme.with(|theme| background.with_value(|item| same_background(item, &theme.background)));
            v! {
                <button
                    class="swatch"
                    class:active=active
                    style:background=item.value
                    title=item.name
                    aria-label=format!("Fondo {}", item.name)
                    on:click=move |_| set(&|theme| theme.background = background.get_value())
                ></button>
            }
        })
        .collect_view();
    let files = move || {
        media
            .get()
            .into_iter()
            .map(|item| {
                let background = StoredValue::new(media_background(&item));
                let active =
                    move || theme.with(|theme| background.with_value(|item| same_background(item, &theme.background)));
                v! {
                    <button
                        class="swatch file"
                        class:active=active
                        title=item.name.clone()
                        aria-label=format!("Fondo {}", item.name)
                        data-fondo-medio=item.id.to_string()
                        on:click=move |_| set(&|theme| theme.background = background.get_value())
                    >
                        <Thumb item=item.clone() scope="s-estilos" />
                    </button>
                }
            })
            .collect_view()
    };

    v! {
        <h2>"Personalizar"</h2>
        <Screen id="estilo-muestra" state=Signal::derive(move || showing(Some(sample("Salmos 23:1", theme.get())))) />

        <label>
            "Fuente "
            <select id="estilo-fuente" on:change:target=move |event| set(&|theme| theme.font = event.target().value())>
                {fonts}
            </select>
        </label>
        <div class="row">
            <label class="grow">
                "Grosor "
                <select
                    id="estilo-grosor"
                    on:change:target=move |event| set(&|theme| theme.weight = event.target().value().parse().unwrap_or(600))
                >
                    {weights}
                </select>
            </label>
            <label class="check">{check(Some("estilo-cursiva"), |theme| theme.italic, |theme, on| theme.italic = on)} " Cursiva"</label>
        </div>
        <label>
            {move || format!("Tamaño · {} % ", percent(theme.with(|theme| theme.scale)))}
            {range("estilo-tamano", ("0.5", "2", "0.05"), |theme| theme.scale, |theme, value| theme.scale = value)}
        </label>
        <label>
            {move || format!("Margen · {} % de la pantalla ", percent(theme.with(|theme| theme.margin)))}
            {range("estilo-margen", ("0", "0.2", "0.01"), |theme| theme.margin, |theme, value| theme.margin = value)}
        </label>
        <p class="hint">
            "Es una proporción: el mismo margen en una tele de 32\" que en una de 70\" o en el proyector."
        </p>
        <label>
            {move || format!("Interlineado · {:.2} ", theme.with(|theme| theme.line_height))}
            {range("estilo-interlineado", ("0.9", "2", "0.05"), |theme| theme.line_height, |theme, value| theme.line_height = value)}
        </label>
        <div class="row">
            <label class="color">
                "Color de letra "
                <input
                    id="estilo-color"
                    type="color"
                    prop:value=move || theme.with(|theme| theme.color.clone())
                    on:input:target=move |event| set(&|theme| theme.color = event.target().value())
                />
            </label>
            <label class="color">
                "Título "
                <input
                    type="color"
                    prop:value=move || theme.with(|theme| theme.title_color.clone())
                    on:input:target=move |event| set(&|theme| theme.title_color = event.target().value())
                />
            </label>
            <label class="check">{check(None, |theme| theme.uppercase, |theme, on| theme.uppercase = on)} " Mayúsculas"</label>
            <label class="check">{check(None, |theme| theme.shadow, |theme, on| theme.shadow = on)} " Sombra"</label>
            <label class="check">
                {check(
                    Some("estilo-contorno"),
                    |theme| theme.outline_color.is_some(),
                    |theme, on| theme.outline_color = on.then(|| "#000000".into()),
                )}
                " Contorno"
            </label>
            <label class="color">
                "Color del contorno "
                <input
                    id="estilo-color-contorno"
                    type="color"
                    prop:value=move || theme.with(|theme| theme.outline_color.clone().unwrap_or_else(|| "#000000".into()))
                    disabled=move || !has_outline.get()
                    on:input:target=move |event| set(&|theme| theme.outline_color = Some(event.target().value()))
                />
            </label>
        </div>
        {move || {
            has_outline.get().then(|| v! {
                <label>
                    {move || format!("Grosor del contorno · {} % ", (theme.with(|theme| theme.outline_width) * 1000.0).round() / 10.0)}
                    {range(
                        "estilo-grosor-contorno",
                        ("0.01", "0.15", "0.005"),
                        |theme| theme.outline_width,
                        |theme, value| theme.outline_width = value,
                    )}
                </label>
            })
        }}

        <span class="legend">"Fondo"</span>
        <div class="swatches">{swatches}{files}</div>
        {move || media.with(Vec::is_empty).then(|| v! {
            <p class="hint">"Las fotos y videos del menú Medios también aparecen acá como fondo."</p>
        })}
    }
}
