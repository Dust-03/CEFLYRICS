//! Estado "al aire": la única fuente de verdad de lo que se ve en todas las salidas.
//! Vive en el proceso principal; los renderers lo reciben y lo cambian solo con acciones.
//! Port de `src/shared/state.ts`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::theme::{Theme, parse_theme};
use crate::timers::{ShownTimer, TimerLayout, TimerRun, parse_timer_run};
use crate::util::{js_slice, truthy};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Image,
    Video,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlideMedia {
    pub kind: MediaKind,
    pub url: String,
    #[serde(rename = "loop")]
    pub loop_: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slide {
    pub body: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<Theme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<SlideMedia>,
}

impl Slide {
    /// El mismo contenido, aunque le hayan cambiado el estilo.
    pub fn is_same(&self, other: &Slide) -> bool {
        let url = |slide: &Slide| slide.media.as_ref().map(|media| media.url.clone());
        self.body == other.body && self.title == other.title && url(self) == url(other)
    }
}

// F8 wallpaper, F9 solo fondo, F10 negro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OverrideMode {
    Wallpaper,
    Background,
    Black,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputMode {
    Live,
    Wallpaper,
    Background,
    Black,
}

impl OutputMode {
    pub fn from_override(mode: OverrideMode) -> Self {
        match mode {
            OverrideMode::Wallpaper => OutputMode::Wallpaper,
            OverrideMode::Background => OutputMode::Background,
            OverrideMode::Black => OutputMode::Black,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnAirState {
    pub rev: u64,
    // La revisión en la que se mandó al aire lo que se ve: distingue un reenvío de cualquier otro cambio.
    #[serde(default)]
    pub slide_rev: u64,
    pub slide: Option<Slide>,
    pub mode: OutputMode,
    pub timers: Vec<TimerRun>,
    pub shown_timer: Option<ShownTimer>,
}

impl Default for OnAirState {
    fn default() -> Self {
        Self::initial()
    }
}

impl OnAirState {
    pub fn initial() -> Self {
        OnAirState { rev: 0, slide_rev: 0, slide: None, mode: OutputMode::Live, timers: Vec::new(), shown_timer: None }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Action {
    ShowSlide { slide: Slide },
    Clear,
    ToggleMode { mode: OverrideMode },
    TimerRun { run: TimerRun },
    TimerStop { id: String },
    TimerShow { id: String, layout: TimerLayout },
    TimerHide,
}

pub fn reduce(state: &OnAirState, action: Action) -> OnAirState {
    match action {
        Action::ShowSlide { slide } => OnAirState {
            rev: state.rev + 1,
            slide_rev: state.rev + 1,
            slide: Some(slide),
            mode: OutputMode::Live,
            // A pantalla completa taparía lo que se acaba de mandar. Sigue contando.
            shown_timer: state.shown_timer.clone().filter(|shown| shown.layout == TimerLayout::Corner),
            ..state.clone()
        },
        Action::Clear => {
            // Sin nada que limpiar, no hay cambio. Los temporizadores siguen corriendo.
            if state.slide.is_none() && state.mode == OutputMode::Live && state.shown_timer.is_none() {
                return state.clone();
            }
            OnAirState { rev: state.rev + 1, slide: None, mode: OutputMode::Live, shown_timer: None, ..state.clone() }
        }
        Action::ToggleMode { mode } => {
            let next = if state.mode == OutputMode::from_override(mode) {
                OutputMode::Live
            } else {
                OutputMode::from_override(mode)
            };
            OnAirState { rev: state.rev + 1, mode: next, ..state.clone() }
        }
        Action::TimerRun { run } => {
            let mut timers: Vec<TimerRun> = state.timers.iter().filter(|item| item.id != run.id).cloned().collect();
            timers.push(run);
            OnAirState { rev: state.rev + 1, timers, ..state.clone() }
        }
        Action::TimerStop { id } => {
            let timers: Vec<TimerRun> = state.timers.iter().filter(|run| run.id != id).cloned().collect();
            let shown_timer = state.shown_timer.clone().filter(|shown| shown.id != id);
            OnAirState { rev: state.rev + 1, timers, shown_timer, ..state.clone() }
        }
        Action::TimerShow { id, layout } => {
            if !state.timers.iter().any(|run| run.id == id) {
                return state.clone();
            }
            OnAirState {
                rev: state.rev + 1,
                mode: OutputMode::Live,
                shown_timer: Some(ShownTimer { id, layout }),
                ..state.clone()
            }
        }
        Action::TimerHide => {
            if state.shown_timer.is_some() {
                OnAirState { rev: state.rev + 1, shown_timer: None, ..state.clone() }
            } else {
                state.clone()
            }
        }
    }
}

fn parse_media(input: &Value) -> Option<SlideMedia> {
    let object = input.as_object()?;
    let kind = match object.get("kind")?.as_str()? {
        "image" => MediaKind::Image,
        "video" => MediaKind::Video,
        _ => return None,
    };
    let url = object.get("url")?.as_str()?;
    if !url.starts_with("cef-media://") {
        return None;
    }
    let thumb = object
        .get("thumb")
        .and_then(Value::as_str)
        .filter(|thumb| thumb.starts_with("cef-media://"))
        .map(|thumb| js_slice(thumb, 200));
    Some(SlideMedia { kind, url: js_slice(url, 200), loop_: object.get("loop").map(truthy).unwrap_or(false), thumb })
}

fn parse_slide(input: &Value) -> Option<Slide> {
    let object = input.as_object()?;
    let body = object.get("body")?.as_str()?;
    let title = object.get("title")?.as_str()?;
    let theme = match object.get("theme") {
        None => None,
        Some(value) => Some(parse_theme(value)?),
    };
    let media = match object.get("media") {
        None => None,
        Some(value) => Some(parse_media(value)?),
    };
    Some(Slide { body: js_slice(body, 20_000), title: js_slice(title, 500), theme, media })
}

// Lo que llega por IPC no se da por bueno: viene de un proceso con menos privilegios.
pub fn parse_action(input: &Value) -> Option<Action> {
    let action = input.as_object()?;
    let kind = action.get("type")?.as_str()?;
    match kind {
        "clear" => Some(Action::Clear),
        "toggle-mode" => {
            let mode = match action.get("mode")?.as_str()? {
                "wallpaper" => OverrideMode::Wallpaper,
                "background" => OverrideMode::Background,
                "black" => OverrideMode::Black,
                _ => return None,
            };
            Some(Action::ToggleMode { mode })
        }
        "timer-hide" => Some(Action::TimerHide),
        "timer-run" => Some(Action::TimerRun { run: parse_timer_run(action.get("run")?)? }),
        "timer-stop" => Some(Action::TimerStop { id: action.get("id")?.as_str()?.to_string() }),
        "timer-show" => {
            let id = action.get("id")?.as_str()?.to_string();
            let layout = match action.get("layout")?.as_str()? {
                "full" => TimerLayout::Full,
                "corner" => TimerLayout::Corner,
                _ => return None,
            };
            Some(Action::TimerShow { id, layout })
        }
        "show-slide" => Some(Action::ShowSlide { slide: parse_slide(action.get("slide")?)? }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn slide() -> Slide {
        Slide { body: "En el principio".into(), title: "Génesis 1:1".into(), theme: None, media: None }
    }

    fn run(id: &str, ends_at: Option<f64>) -> TimerRun {
        TimerRun {
            id: id.into(),
            label: String::new(),
            message: String::new(),
            ends_at,
            remaining_ms: 0.0,
            theme: None,
        }
    }

    #[test]
    fn lo_que_se_manda_al_aire_le_gana_a_logo_fondo_y_negro() {
        for mode in [OverrideMode::Wallpaper, OverrideMode::Background, OverrideMode::Black] {
            let covered = reduce(&OnAirState::initial(), Action::ToggleMode { mode });
            let shown = reduce(&covered, Action::ShowSlide { slide: slide() });
            assert_eq!(shown.mode, OutputMode::Live);
            assert_eq!(shown.slide, Some(slide()));
        }
        let running = reduce(&OnAirState::initial(), Action::TimerRun { run: run("t", Some(1.0)) });
        let running = reduce(&running, Action::ToggleMode { mode: OverrideMode::Black });
        let shown = reduce(&running, Action::TimerShow { id: "t".into(), layout: TimerLayout::Full });
        assert_eq!(shown.mode, OutputMode::Live);
    }

    #[test]
    fn mostrar_y_limpiar() {
        let shown = reduce(&OnAirState::initial(), Action::ShowSlide { slide: slide() });
        assert_eq!(shown.slide, Some(slide()));
        assert_eq!(shown.rev, 1);
        let cleared = reduce(&shown, Action::Clear);
        assert_eq!(cleared.slide, None);
        assert_eq!(cleared.mode, OutputMode::Live);
        assert_eq!(cleared.rev, 2);
    }

    // Con esto la salida distingue un reenvío (un video terminado vuelve a empezar) de otro cambio.
    #[test]
    fn solo_mandar_algo_al_aire_cambia_la_revision_de_lo_enviado() {
        let shown = reduce(&OnAirState::initial(), Action::ShowSlide { slide: slide() });
        let covered = reduce(&shown, Action::ToggleMode { mode: OverrideMode::Background });
        let timed = reduce(&covered, Action::TimerRun { run: run("t", Some(1.0)) });
        assert_eq!([shown.slide_rev, covered.slide_rev, timed.slide_rev], [1, 1, 1]);
        assert_eq!(reduce(&timed, Action::ShowSlide { slide: slide() }).slide_rev, timed.rev + 1);
        assert_eq!(serde_json::to_value(&timed).unwrap()["slideRev"], 1);
    }

    #[test]
    fn limpiar_sin_nada_al_aire_no_genera_un_cambio() {
        assert_eq!(reduce(&OnAirState::initial(), Action::Clear), OnAirState::initial());
    }

    #[test]
    fn los_modos_se_prenden_y_se_apagan() {
        let black = reduce(&OnAirState::initial(), Action::ToggleMode { mode: OverrideMode::Black });
        assert_eq!(black.mode, OutputMode::Black);
        let live = reduce(&black, Action::ToggleMode { mode: OverrideMode::Black });
        assert_eq!(live.mode, OutputMode::Live);
        let wallpaper = reduce(&black, Action::ToggleMode { mode: OverrideMode::Wallpaper });
        assert_eq!(wallpaper.mode, OutputMode::Wallpaper);
    }

    #[test]
    fn las_acciones_invalidas_se_rechazan() {
        for input in [
            json!(null),
            json!("clear"),
            json!({}),
            json!({"type": "borrar-todo"}),
            json!({"type": "toggle-mode", "mode": "live"}),
        ] {
            assert_eq!(parse_action(&input), None, "entrada: {input}");
        }
        assert_eq!(parse_action(&json!({"type": "show-slide", "slide": {"body": 1, "title": ""}})), None);
        assert_eq!(
            parse_action(&json!({"type": "show-slide", "slide": {"body": "x", "title": "y", "extra": 1}})),
            Some(Action::ShowSlide { slide: Slide { body: "x".into(), title: "y".into(), theme: None, media: None } })
        );
    }

    #[test]
    fn temporizadores() {
        let state = reduce(&OnAirState::initial(), Action::TimerRun { run: run("a", Some(10_000.0)) });
        let state = reduce(&state, Action::TimerRun { run: run("b", Some(10_000.0)) });
        let ids: Vec<&str> = state.timers.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        let state = reduce(&state, Action::TimerShow { id: "a".into(), layout: TimerLayout::Full });
        let state = reduce(&state, Action::TimerShow { id: "b".into(), layout: TimerLayout::Corner });
        assert_eq!(state.shown_timer, Some(ShownTimer { id: "b".into(), layout: TimerLayout::Corner }));
        let state = reduce(&state, Action::TimerRun { run: run("a", None) });
        assert_eq!(state.timers.len(), 2);
        assert_eq!(state.timers.iter().find(|r| r.id == "a").unwrap().ends_at, None);

        assert_eq!(
            reduce(&OnAirState::initial(), Action::TimerShow { id: "x".into(), layout: TimerLayout::Full }),
            OnAirState::initial()
        );
        let state = reduce(&OnAirState::initial(), Action::TimerRun { run: run("a", Some(10_000.0)) });
        let state = reduce(&state, Action::TimerShow { id: "a".into(), layout: TimerLayout::Full });
        let state = reduce(&state, Action::TimerStop { id: "a".into() });
        assert!(state.timers.is_empty());
        assert_eq!(state.shown_timer, None);

        let state = reduce(&OnAirState::initial(), Action::TimerRun { run: run("a", Some(10_000.0)) });
        let state = reduce(&state, Action::TimerShow { id: "a".into(), layout: TimerLayout::Corner });
        let state = reduce(&state, Action::Clear);
        assert_eq!(state.shown_timer, None);
        assert_eq!(state.timers.len(), 1);

        for (layout, stays) in [(TimerLayout::Full, false), (TimerLayout::Corner, true)] {
            let state = reduce(&state, Action::TimerShow { id: "a".into(), layout });
            let state = reduce(&state, Action::ShowSlide { slide: slide() });
            assert_eq!(state.shown_timer.is_some(), stays);
            assert_eq!(state.timers.len(), 1);
        }
    }
}
