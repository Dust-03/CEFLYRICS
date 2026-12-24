use std::time::Duration;

use ceflyrics_core::api::TimerInput;
use ceflyrics_core::state::Action;
use ceflyrics_core::timers::{TimerConfig, TimerKind, TimerLayout, format_remaining, remaining_ms};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};

use super::{Console, REMOVE_FAILED, Tab};
use crate::bridge::{self, call, dispatch, send};

macro_rules! v { ($($t:tt)*) => { view! { class = "s-tiempo", $($t)* } }; }

/// Lo que se está escribiendo. Los minutos y segundos se juntan al guardar.
#[derive(Clone, PartialEq)]
struct Form {
    id: Option<i64>,
    name: String,
    kind: TimerKind,
    minutes: String,
    secs: String,
    clock: String,
    message: String,
}

impl Form {
    fn empty() -> Self {
        Self {
            id: None,
            name: String::new(),
            kind: TimerKind::Duration,
            minutes: "5".into(),
            secs: "0".into(),
            clock: "19:00".into(),
            message: String::new(),
        }
    }

    fn of(timer: &TimerConfig) -> Self {
        Self {
            id: Some(timer.id),
            name: timer.name.clone(),
            kind: timer.kind,
            minutes: (timer.seconds / 60).to_string(),
            secs: (timer.seconds % 60).to_string(),
            clock: if timer.clock.is_empty() { "19:00".into() } else { timer.clock.clone() },
            message: timer.message.clone(),
        }
    }

    fn input(self) -> TimerInput {
        let number = |text: &str| text.parse::<f64>().unwrap_or(0.0).max(0.0);
        TimerInput {
            id: self.id,
            name: self.name,
            kind: self.kind,
            seconds: (number(&self.minutes) * 60.0 + number(&self.secs)) as i64,
            clock: self.clock,
            message: self.message,
        }
    }
}

#[component]
pub fn TimersPanel() -> impl IntoView {
    let console = expect_context::<Console>();
    let timers = RwSignal::new(Vec::<TimerConfig>::new());
    let form = RwSignal::new(None::<Form>);
    let error = RwSignal::new(String::new());
    let remove_error = RwSignal::new("");
    let confirm_delete = RwSignal::new(None::<i64>);
    let now = RwSignal::new(js_sys::Date::now());
    console.on_home(Tab::Timers, move || {
        form.set(None);
        confirm_delete.set(None);
        remove_error.set("");
    });
    let refresh = move || spawn_local(bridge::load(timers, "timers.list", json!([])));
    refresh();
    bridge::on("timers", move |_: Value| refresh());

    let ticking =
        Memo::new(move |_| console.tab.get() == Tab::Timers && console.on_air.with(|state| !state.timers.is_empty()));
    Effect::new(move |_| {
        if ticking.get() {
            now.set(js_sys::Date::now());
            let tick = set_interval_with_handle(move || now.set(js_sys::Date::now()), Duration::from_millis(500));
            on_cleanup(move || {
                if let Ok(tick) = tick {
                    tick.clear();
                }
            });
        }
    });

    let edit = move |value: Form| {
        error.set(String::new());
        form.set(Some(value));
    };
    let save = move |_| {
        let Some(value) = form.get_untracked() else { return };
        spawn_local(async move {
            match call::<i64>("timers.save", json!([value.input()])).await {
                Ok(_) => form.set(None),
                Err(message) => error.set(message),
            }
        });
    };
    let has_form = Memo::new(move |_| form.with(Option::is_some));
    let editor = move || {
        let field =
            move |read: fn(&Form) -> String| move || form.with(|form| form.as_ref().map(read).unwrap_or_default());
        let write = move |change: fn(&mut Form, String), value: String| {
            form.update(|form| {
                if let Some(form) = form {
                    change(form, value);
                }
            });
        };
        let kind = Memo::new(move |_| form.with(|form| form.as_ref().map_or(TimerKind::Duration, |form| form.kind)));
        let choose = move |kind: TimerKind| {
            form.update(|form| {
                if let Some(form) = form {
                    form.kind = kind;
                }
            });
        };
        let time = move || {
            match kind.get() {
            TimerKind::Duration => v! {
                <div class="row">
                    <label>
                        "Minutos "
                        <input
                            id="temporizador-minutos"
                            type="number"
                            min="0"
                            prop:value=field(|form| form.minutes.clone())
                            on:input:target=move |event| write(|form, value| form.minutes = value, event.target().value())
                        />
                    </label>
                    <label>
                        "Segundos "
                        <input
                            id="temporizador-segundos"
                            type="number"
                            min="0"
                            max="59"
                            prop:value=field(|form| form.secs.clone())
                            on:input:target=move |event| write(|form, value| form.secs = value, event.target().value())
                        />
                    </label>
                </div>
            }
            .into_any(),
            TimerKind::Clock => v! {
                <div class="row">
                    <label>
                        "Hora "
                        <input
                            id="temporizador-hora"
                            type="time"
                            prop:value=field(|form| form.clock.clone())
                            on:input:target=move |event| write(|form, value| form.clock = value, event.target().value())
                        />
                    </label>
                </div>
            }
            .into_any(),
        }
        };
        v! {
            <div class="form" id="temporizador-form">
                <input
                    id="temporizador-nombre"
                    type="text"
                    placeholder="Nombre, por ejemplo: Comienza el culto"
                    prop:value=field(|form| form.name.clone())
                    on:input:target=move |event| write(|form, value| form.name = value, event.target().value())
                />
                <div class="kinds" role="radiogroup" aria-label="Tipo">
                    <label class:active=move || kind.get() == TimerKind::Duration>
                        <input
                            type="radio"
                            name="tipo"
                            value="duration"
                            prop:checked=move || kind.get() == TimerKind::Duration
                            on:change=move |_| choose(TimerKind::Duration)
                        />
                        <strong>"Duración"</strong>
                        <small>"Ponés un tiempo y arranca"</small>
                    </label>
                    <label class:active=move || kind.get() == TimerKind::Clock>
                        <input
                            id="temporizador-tipo-hora"
                            type="radio"
                            name="tipo"
                            value="clock"
                            prop:checked=move || kind.get() == TimerKind::Clock
                            on:change=move |_| choose(TimerKind::Clock)
                        />
                        <strong>"Hasta una hora"</strong>
                        <small>"Cuenta atrás hasta esa hora"</small>
                    </label>
                </div>
                {time}
                <input
                    id="temporizador-mensaje"
                    type="text"
                    placeholder="Mensaje al llegar a cero (opcional): ¡Comenzamos!"
                    prop:value=field(|form| form.message.clone())
                    on:input:target=move |event| write(|form, value| form.message = value, event.target().value())
                />
                {move || {
                    let error = error.get();
                    (!error.is_empty()).then(|| v! { <p id="temporizador-error" class="error">{error}</p> })
                }}
                <div class="actions">
                    <button id="temporizador-guardar" class="primary" on:click=save>"Guardar"</button>
                    <button on:click=move |_| form.set(None)>"Cancelar"</button>
                </div>
            </div>
        }
    };

    let row = move |timer: TimerConfig| {
        let id = timer.id;
        let run = Memo::new(move |_| {
            console.on_air.with(|state| state.timers.iter().find(|run| run.id == id.to_string()).cloned())
        });
        let shown = Memo::new(move |_| {
            console.on_air.with(|state| {
                state.shown_timer.as_ref().filter(|shown| shown.id == id.to_string()).map(|shown| shown.layout)
            })
        });
        let runs = Memo::new(move |_| run.with(|run| run.as_ref().is_some_and(|run| run.ends_at.is_some())));
        let exists = Memo::new(move |_| run.with(Option::is_some));
        let is_clock = timer.kind == TimerKind::Clock;
        let idle = if is_clock {
            format!("Hasta las {}", timer.clock)
        } else {
            format_remaining(timer.seconds as f64 * 1000.0)
        };
        let kind = if is_clock { idle.clone() } else { "Duración".to_string() };
        let time = move || match run.get() {
            Some(run) => format_remaining(remaining_ms(&run, now.get())),
            None => idle.clone(),
        };
        let start = move || {
            if runs.get() {
                (!is_clock)
                    .then(|| v! { <button data-pausar="" on:click=move |_| send("timers.pause", json!([id]))>"Pausa"</button> })
                    .into_any()
            } else {
                v! {
                    <button data-iniciar="" class="primary" on:click=move |_| send("timers.start", json!([id]))>
                        {move || if exists.get() { "Seguir" } else { "Iniciar" }}
                    </button>
                }
                .into_any()
            }
        };
        let stop = move || {
            exists.get().then(|| {
                v! { <button data-detener="" on:click=move |_| dispatch(&Action::TimerStop { id: id.to_string() })>"Detener"</button> }
            })
        };
        let show = move |layout: TimerLayout| move |_| send("timers.show", json!([id, layout]));
        let delete = move || {
            if confirm_delete.get() == Some(id) {
                v! {
                    <button
                        data-borrar-si=""
                        class="live"
                        on:click=move |_| {
                            confirm_delete.set(None);
                            spawn_local(async move {
                                let removed = call::<Value>("timers.remove", json!([id])).await.is_ok();
                                remove_error.set(if removed { "" } else { REMOVE_FAILED });
                            });
                        }
                    >
                        "Sí, borrar"
                    </button>
                    <button on:click=move |_| confirm_delete.set(None)>"No"</button>
                }
                .into_any()
            } else {
                v! { <button data-borrar="" on:click=move |_| confirm_delete.set(Some(id))>"Borrar"</button> }
                    .into_any()
            }
        };
        let name = timer.name.clone();
        v! {
            <li class="timer" class:running=runs class:on-air=move || shown.get().is_some()>
                <div class="info">
                    <strong>{name}</strong>
                    <small>{kind}</small>
                </div>
                <div class="time">{time}</div>
                <div class="controls">
                    {start}
                    {stop}
                    <button
                        data-completa=""
                        class:live=move || shown.get() == Some(TimerLayout::Full)
                        on:click=show(TimerLayout::Full)
                    >
                        "Pantalla completa"
                    </button>
                    <button
                        data-esquina=""
                        class:live=move || shown.get() == Some(TimerLayout::Corner)
                        on:click=show(TimerLayout::Corner)
                    >
                        "En la esquina"
                    </button>
                    <button data-editar="" on:click=move |_| edit(Form::of(&timer))>"Editar"</button>
                    {delete}
                </div>
            </li>
        }
    };
    let list = move || {
        let list = timers.get();
        if list.is_empty() {
            return (!has_form.get())
                .then(
                    || v! { <li class="empty">"Creá un temporizador: por duración, o hasta una hora del culto."</li> },
                )
                .into_any();
        }
        list.into_iter().map(row).collect_view().into_any()
    };

    v! {
        <div class="panel">
            <div>
                <button id="temporizador-nuevo" class="primary" on:click=move |_| edit(Form::empty())>
                    "+ Nuevo temporizador"
                </button>
                {move || {
                    let error = remove_error.get();
                    (!error.is_empty()).then(|| v! { <p class="error" role="alert">{error}</p> })
                }}
            </div>
            {move || has_form.get().then(editor)}
            <ul id="temporizadores">{list}</ul>
        </div>
    }
}
