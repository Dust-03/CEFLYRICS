use std::time::Duration;

use ceflyrics_core::state::Action;
use ceflyrics_core::timers::{TimerConfig, TimerKind, TimerLayout, format_remaining, remaining_ms};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};

use super::connection;
use super::remote::Phone;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-remoto", $($t)* } }; }

#[derive(Clone)]
pub struct TimerForm {
    name: String,
    kind: TimerKind,
    minutes: String,
    clock: String,
    message: String,
}

#[component]
pub fn Timers() -> impl IntoView {
    let phone = expect_context::<Phone>();
    let form = phone.timer_form;
    let has_form = Memo::new(move |_| form.with(Option::is_some));
    move || if has_form.get() { view! { <Editor /> }.into_any() } else { view! { <List /> }.into_any() }
}

#[component]
fn Editor() -> impl IntoView {
    let phone = expect_context::<Phone>();
    let form = phone.timer_form;
    let error = RwSignal::new("");
    let field =
        move |read: fn(&TimerForm) -> String| move || form.with(|form| form.as_ref().map(read).unwrap_or_default());
    let write = move |change: fn(&mut TimerForm, String), value: String| {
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
    let save = move |_| {
        let Some(TimerForm { name, kind, minutes, clock, message }) = form.get_untracked() else { return };
        let seconds = (minutes.parse::<f64>().unwrap_or(0.0) * 60.0).round() as i64;
        if name.trim().is_empty() {
            error.set("Poné un nombre.");
        } else if kind == TimerKind::Duration && seconds <= 0 {
            error.set("Poné una duración mayor a cero.");
        } else if kind == TimerKind::Clock && clock.is_empty() {
            error.set("Elegí una hora.");
        } else {
            spawn_local(async move {
                let input =
                    json!([{ "name": name, "kind": kind, "seconds": seconds, "clock": clock, "message": message }]);
                match phone.connection.call::<i64>("timers.save", input).await {
                    Some(_) => form.set(None),
                    None => error.set("No se pudo guardar."),
                }
                phone.load_timers().await;
            });
        }
    };
    let time = move || match kind.get() {
        TimerKind::Duration => v! {
            <label>
                "Minutos "
                <input
                    id="control-temporizador-minutos"
                    type="number"
                    min="0"
                    inputmode="decimal"
                    prop:value=field(|form| form.minutes.clone())
                    on:input:target=move |event| write(|form, value| form.minutes = value, event.target().value())
                />
            </label>
        }
        .into_any(),
        TimerKind::Clock => v! {
            <label>
                "Hora "
                <input
                    id="control-temporizador-hora"
                    type="time"
                    prop:value=field(|form| form.clock.clone())
                    on:input:target=move |event| write(|form, value| form.clock = value, event.target().value())
                />
            </label>
        }
        .into_any(),
    };
    v! {
        <div class="timer-form" id="control-temporizador-form">
            <input
                id="control-temporizador-nombre"
                placeholder="Nombre: Comienza el culto"
                maxlength="60"
                prop:value=field(|form| form.name.clone())
                on:input:target=move |event| write(|form, value| form.name = value, event.target().value())
            />
            <div class="kinds">
                <button
                    class:primary=move || kind.get() == TimerKind::Duration
                    on:click=move |_| choose(TimerKind::Duration)
                >
                    "Temporizador"
                </button>
                <button
                    id="control-temporizador-hasta"
                    class:primary=move || kind.get() == TimerKind::Clock
                    on:click=move |_| choose(TimerKind::Clock)
                >
                    "Hasta una hora"
                </button>
            </div>
            {time}
            <input
                placeholder="Mensaje al llegar a cero (opcional)"
                maxlength="200"
                prop:value=field(|form| form.message.clone())
                on:input:target=move |event| write(|form, value| form.message = value, event.target().value())
            />
            {move || {
                let error = error.get();
                (!error.is_empty()).then(|| v! { <p class="timer-error">{error}</p> })
            }}
            <div class="kinds">
                <button on:click=move |_| form.set(None)>"Cancelar"</button>
                <button id="control-temporizador-guardar" class="primary" on:click=save>"Guardar"</button>
            </div>
        </div>
    }
}

#[component]
fn List() -> impl IntoView {
    let phone = expect_context::<Phone>();
    let clock_now = RwSignal::new(connection::now());
    let ticking = Memo::new(move |_| phone.on_air.with(|state| !state.timers.is_empty()));
    Effect::new(move |_| {
        if ticking.get() {
            clock_now.set(connection::now());
            let tick = set_interval_with_handle(move || clock_now.set(connection::now()), Duration::from_millis(500));
            on_cleanup(move || {
                if let Ok(tick) = tick {
                    tick.clear();
                }
            });
        }
    });
    let send = move |method: &'static str, args: Value| {
        spawn_local(async move { drop(phone.connection.call::<Value>(method, args).await) });
    };

    let row = move |timer: TimerConfig| {
        let id = timer.id;
        let run = Memo::new(move |_| {
            phone.on_air.with(|state| state.timers.iter().find(|run| run.id == id.to_string()).cloned())
        });
        let shown = Memo::new(move |_| {
            phone.on_air.with(|state| {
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
        let kind = if is_clock { idle.clone() } else { "Temporizador".to_string() };
        let time = move || match run.get() {
            Some(run) => format_remaining(remaining_ms(&run, clock_now.get())),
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
            exists.get().then(|| v! {
                <button data-detener="" on:click=move |_| phone.connection.dispatch(&Action::TimerStop { id: id.to_string() })>
                    "Detener"
                </button>
            })
        };
        v! {
            <li class="timer">
                <div class="timer-head">
                    <div>
                        <b>{timer.name}</b>
                        <small>{kind}</small>
                    </div>
                    <strong>{time}</strong>
                </div>
                <div class="timer-actions">
                    {start}
                    {stop}
                    <button
                        data-completa=""
                        class:live=move || shown.get() == Some(TimerLayout::Full)
                        on:click=move |_| send("timers.show", json!([id, TimerLayout::Full]))
                    >
                        "Pantalla"
                    </button>
                    <button
                        data-esquina=""
                        class:live=move || shown.get() == Some(TimerLayout::Corner)
                        on:click=move |_| send("timers.show", json!([id, TimerLayout::Corner]))
                    >
                        "Esquina"
                    </button>
                </div>
            </li>
        }
    };
    let new_timer = move |_| {
        phone.timer_form.set(Some(TimerForm {
            name: String::new(),
            kind: TimerKind::Duration,
            minutes: "5".into(),
            clock: "19:00".into(),
            message: String::new(),
        }));
    };
    v! {
        <button id="control-temporizador-nuevo" on:click=new_timer>"+ Nuevo"</button>
        {move || {
            let timers = phone.timers.get();
            if timers.is_empty() {
                v! { <p class="empty">"Creá un temporizador o una cuenta atrás hasta una hora."</p> }.into_any()
            } else {
                v! { <ul id="control-temporizadores">{timers.into_iter().map(row).collect_view()}</ul> }.into_any()
            }
        }}
    }
}
