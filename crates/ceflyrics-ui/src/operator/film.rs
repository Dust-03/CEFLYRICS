//! La tira de diapositivas: lo que rodea a lo elegido (la canción, el capítulo o los medios), para
//! verlo venir y pasar de una a otra. Los botones ‹ › y las flechas la recorren.

use ceflyrics_core::api::{BibleVerse, Song};
use ceflyrics_core::song_text::label_name;
use ceflyrics_core::state::Slide;
use ceflyrics_core::theme::{Background, font_css};
use ceflyrics_core::verse_parts::verse_parts;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::json;

use super::{Console, ItemKind, PreviewItem};
use crate::bridge::call;
use crate::common::media_slide;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-tira", $($t)* } }; }

#[derive(Clone, PartialEq)]
pub struct Frame {
    pub item: PreviewItem,
    label: String,
}

/// De dónde salen las diapositivas de la tira.
#[derive(Clone, PartialEq, Debug)]
enum Group {
    Song(i64),
    Chapter { version: String, book: i64, chapter: i64 },
    Media,
}

/// La Biblia de un versículo va al final del título: "Juan 3:16 · RV1909".
pub fn version_of(slide: &Slide) -> Option<&str> {
    slide.title.rsplit_once(" · ").map(|(_, version)| version)
}

fn group_of(item: &PreviewItem) -> Option<Group> {
    let (kind, id) = item.key.as_deref()?.split_once(':')?;
    match kind {
        "song" => id.split(':').next()?.parse().ok().map(Group::Song),
        "media" => Some(Group::Media),
        "bible" => {
            let vid: i64 = id.parse().ok()?;
            let version = version_of(&item.slide)?.to_string();
            Some(Group::Chapter { version, book: vid / 1_000_000, chapter: vid / 1000 % 1000 })
        }
        _ => None,
    }
}

async fn load(group: Group) -> Vec<Frame> {
    match group {
        Group::Song(id) => {
            let song: Option<Song> = call("songs.get", json!([id])).await.unwrap_or(None);
            let slides = song.map(|song| song.slides).unwrap_or_default();
            let frame = |(index, slide): (usize, &ceflyrics_core::song_text::SongSlide)| Frame {
                label: label_name(&slide.label),
                item: PreviewItem {
                    kind: ItemKind::Song,
                    key: Some(format!("song:{id}:{index}")),
                    slide: Slide { body: slide.text.clone(), title: String::new(), theme: None, media: None },
                },
            };
            slides.iter().enumerate().map(frame).collect()
        }
        Group::Chapter { version, book, chapter } => {
            let verses: Vec<BibleVerse> =
                call("bible.chapter", json!([version, book, chapter])).await.unwrap_or_default();
            verses
                .into_iter()
                .flat_map(|verse| {
                    let title = format!("{} · {version}", verse.label);
                    verse_parts(&verse.text).into_iter().map(move |body| Frame {
                        label: format!("Versículo {}", verse.vid % 1000),
                        item: PreviewItem {
                            kind: ItemKind::Bible,
                            key: Some(format!("bible:{}", verse.vid)),
                            slide: Slide { body, title: title.clone(), theme: None, media: None },
                        },
                    })
                })
                .collect()
        }
        Group::Media => Vec::new(),
    }
}

/// Mantiene las diapositivas de lo que está en la vista previa, se vea la tira o no.
pub fn follow_preview(console: Console) {
    let group = Memo::new(move |_| console.preview.with(|item| item.as_ref().and_then(group_of)));
    Effect::new(move |_| {
        console.film_rev.track();
        match group.get() {
            None => console.film.set(Vec::new()),
            Some(Group::Media) => {
                let frame = |item: &ceflyrics_core::api::MediaItem| Frame {
                    label: item.name.clone(),
                    item: PreviewItem {
                        kind: ItemKind::Media,
                        key: Some(format!("media:{}", item.id)),
                        slide: media_slide(item, true),
                    },
                };
                console.film.set(console.media.with(|media| media.iter().map(frame).collect()));
            }
            Some(wanted) => spawn_local(async move {
                let frames = load(wanted.clone()).await;
                if group.get_untracked() == Some(wanted) {
                    console.film.set(frames);
                }
            }),
        }
    });
}

impl Console {
    /// Cuál de la tira está en la vista previa. Un versículo largo son dos, con la misma clave.
    pub fn film_index(self) -> Option<usize> {
        self.preview.with(|preview| {
            let preview = preview.as_ref()?;
            self.film.with(|film| {
                let same_key = |frame: &&Frame| frame.item.key == preview.key;
                film.iter()
                    .position(|frame| same_key(&frame) && frame.item.slide.body == preview.slide.body)
                    .or_else(|| film.iter().position(|frame| same_key(&frame)))
            })
        })
    }

    pub fn next_index(self, forward: bool) -> Option<usize> {
        let index = self.film_index()?;
        let next = if forward { index + 1 } else { index.checked_sub(1)? };
        (next < self.film.with(Vec::len)).then_some(next)
    }

    /// Pasa a la que sigue. Si la que se deja está al aire, la que sigue también sale.
    pub fn step(self, forward: bool) {
        let Some(next) = untrack(|| self.next_index(forward)) else { return };
        let Some(item) = self.film.with_untracked(|film| film.get(next).map(|frame| frame.item.clone())) else {
            return;
        };
        let key = self.preview.with_untracked(|preview| preview.as_ref().and_then(|item| item.key.clone()));
        if key.is_some_and(|key| untrack(|| self.is_on_air(&key))) {
            self.send_to_air(item);
        } else {
            self.show_preview(item);
        }
    }
}

// Aproxima lo que hace el motor para que el texto entre: acá alcanza con reconocer la diapositiva.
fn font_size(text: &str) -> f64 {
    match text.chars().count() {
        0..=40 => 9.0,
        41..=90 => 7.2,
        91..=180 => 5.6,
        181..=280 => 4.6,
        _ => 3.9,
    }
}

/// Una miniatura liviana: un capítulo puede tener 176, y el motor es para las pantallas.
#[component]
fn Miniature(slide: Slide) -> impl IntoView {
    if let Some(media) = slide.media {
        let url = media.thumb.unwrap_or(media.url);
        return v! { <span class="mini"><img src=url alt="" loading="lazy" decoding="async" draggable="false" /></span> }
            .into_any();
    }
    let theme = slide.theme.unwrap_or_else(ceflyrics_core::theme::default_theme);
    let (background, picture) = match theme.background {
        Background::Css { value } => (value, None),
        Background::Image { url, thumb } | Background::Video { url, thumb } => ("#000".into(), thumb.or(Some(url))),
    };
    let text = if theme.uppercase { slide.body.to_uppercase() } else { slide.body };
    let size = format!("{}cqw", font_size(&text) * theme.scale.clamp(0.7, 1.2));
    v! {
        <span class="mini" class:shadow=theme.shadow style:background=background style:color=theme.color>
            {picture.map(|url| v! { <img src=url alt="" loading="lazy" decoding="async" draggable="false" /> })}
            <span
                class="words"
                style:font-family=font_css(&theme.font)
                style:font-weight=theme.weight.to_string()
                style:font-size=size
            >
                {text}
            </span>
        </span>
    }
    .into_any()
}

#[component]
pub fn Film(#[prop(into)] width: Signal<f64>) -> impl IntoView {
    let console = expect_context::<Console>();
    let strip = NodeRef::<html::Div>::new();
    let index = Memo::new(move |_| console.film_index());
    // La elegida queda en el medio, también mientras se cambia el tamaño.
    Effect::new(move |_| {
        width.track();
        console.film.track();
        let index = index.get();
        request_animation_frame(move || {
            let Some(strip) = strip.get_untracked() else { return };
            let Some(frame) = index.and_then(|index| strip.children().item(index as u32)) else { return };
            let (frame, area) = (frame.get_bounding_client_rect(), strip.get_bounding_client_rect());
            let offset = frame.left() + frame.width() / 2.0 - area.left() - area.width() / 2.0;
            strip.set_scroll_left(strip.scroll_left() + offset as i32);
        });
    });
    let frames = move || {
        let film = console.film.get();
        if film.is_empty() {
            return v! { <p class="empty">"Al elegir un versículo, una canción o un medio, lo que sigue aparece acá."</p> }
                .into_any();
        }
        film.into_iter()
            .enumerate()
            .map(|(position, Frame { item, label })| {
                let slide = console.with_theme(&item);
                let (key, body) = (item.key.clone().unwrap_or_default(), item.slide.body.clone());
                let on_air = move || {
                    console.is_on_air(&key)
                        && console.on_air.with(|state| state.slide.as_ref().is_some_and(|slide| slide.body == body))
                };
                let twice = item.clone();
                v! {
                    <button
                        class="frame"
                        class:chosen=move || index.get() == Some(position)
                        class:on-air=on_air
                        title="Clic: vista previa. Doble clic: al aire"
                        on:click=move |_| console.show_preview(item.clone())
                        on:dblclick=move |_| console.send_to_air(twice.clone())
                    >
                        <Miniature slide=slide />
                        <span class="caption">{label}</span>
                    </button>
                }
            })
            .collect_view()
            .into_any()
    };
    v! {
        <div class="film" id="tira" role="group" aria-label="Diapositivas" node_ref=strip hidden=move || width.get() == 0.0>
            {frames}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_tira_sale_de_lo_que_esta_en_la_vista_previa() {
        let item = |kind, key: Option<&str>, title: &str| PreviewItem {
            kind,
            key: key.map(String::from),
            slide: Slide { body: String::new(), title: title.into(), theme: None, media: None },
        };
        let verse = item(ItemKind::Bible, Some("bible:43003016"), "Juan 3:16 · RV1909");
        assert_eq!(group_of(&verse), Some(Group::Chapter { version: "RV1909".into(), book: 43, chapter: 3 }));
        assert_eq!(group_of(&item(ItemKind::Song, Some("song:7:2"), "")), Some(Group::Song(7)));
        assert_eq!(group_of(&item(ItemKind::Media, Some("media:3"), "foto")), Some(Group::Media));
        assert_eq!(group_of(&item(ItemKind::Text, None, "Aviso")), None);
    }
}
