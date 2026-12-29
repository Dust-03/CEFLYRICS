//! Los temporizadores que están contando, a la vista en cualquier menú: se pausan, se ponen y se
//! sacan de la pantalla o se detienen sin ir a buscarlos. Lo usan la consola y el celular.

use std::time::Duration;

use ceflyrics_core::state::{Action, OnAirState};
use ceflyrics_core::timers::{TimerConfig, TimerKind, TimerLayout, format_remaining, remaining_ms};
use leptos::prelude::*;

use crate::common::Icon;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-marcha", $($t)* } }; }

/// `call` pide "timers.start" o "timers.pause" para ese id; `now` es la hora de la PC.
#[component]
pub fn RunningTimers(
    on_air: RwSignal<OnAirState>,
    timers: RwSignal<Vec<TimerConfig>>,
    now: fn() -> f64,
    call: impl Fn(&'static str, i64) + Copy + Send + 'static,
    dispatch: impl Fn(Action) + Copy + Send + 'static,
) -> impl IntoView {
    let ids =
        Memo::new(move |_| on_air.with(|state| state.timers.iter().map(|run| run.id.clone()).collect::<Vec<String>>()));
    let is_empty = Memo::new(move |_| ids.with(Vec::is_empty));
    let clock = RwSignal::new(now());
    Effect::new(move |_| {
        if !is_empty.get() {
            clock.set(now());
            let tick = set_interval_with_handle(move || clock.set(now()), Duration::from_millis(500));
            on_cleanup(move || {
                if let Ok(tick) = tick {
                    tick.clear();
                }
            });
        }
    });

    let row = move |id: String| {
        let id = StoredValue::new(id);
        let is_this = move |other: &str| id.with_value(|id| id == other);
        let run = Memo::new(move |_| on_air.with(|state| state.timers.iter().find(|run| is_this(&run.id)).cloned()));
        let layout = Memo::new(move |_| {
            on_air.with(|state| state.shown_timer.as_ref().filter(|shown| is_this(&shown.id)).map(|shown| shown.layout))
        });
        let shown = move || layout.with(Option::is_some);
        let paused = Memo::new(move |_| run.with(|run| run.as_ref().is_some_and(|run| run.ends_at.is_none())));
        // Hasta una hora no se pausa: el reloj no se detiene.
        let can_pause = Memo::new(move |_| {
            timers.with(|timers| {
                timers.iter().any(|timer| is_this(&timer.id.to_string()) && timer.kind == TimerKind::Duration)
            })
        });
        let label = move || run.with(|run| run.as_ref().map(|run| run.label.clone()));
        let time = move || run.with(|run| run.as_ref().map(|run| format_remaining(remaining_ms(run, clock.get()))));
        let ask = move |method: &'static str| {
            if let Ok(id) = id.with_value(|id| id.parse()) {
                call(method, id);
            }
        };
        let pause = move || {
            can_pause.get().then(|| {
                v! {
                    <button
                        class="pause"
                        data-pausar=""
                        on:click=move |_| ask(if paused.get_untracked() { "timers.start" } else { "timers.pause" })
                    >
                        {move || if paused.get() { "Seguir" } else { "Pausa" }}
                    </button>
                }
            })
        };
        let hide = move || {
            shown().then(|| {
                v! {
                    <button data-sacar="" title="Lo saca de la pantalla. Sigue contando" on:click=move |_| dispatch(Action::TimerHide)>
                        "Sacar"
                    </button>
                }
            })
        };
        let place = move |target: TimerLayout, name: &'static str, icon: &'static str, label: &'static str| {
            v! {
                <button
                    class="place"
                    class:live=move || layout.get() == Some(target)
                    data-poner=name
                    aria-label=label
                    aria-pressed=move || (layout.get() == Some(target)).to_string()
                    title=label
                    on:click=move |_| dispatch(Action::TimerShow { id: id.get_value(), layout: target })
                >
                    <Icon name=icon />
                </button>
            }
        };
        v! {
            <div class="run" class:shown=shown title=label>
                <span class="name">{label}</span>
                <time>{time}</time>
                {pause}
                {place(TimerLayout::Corner, "esquina", "corner", "Ponerlo en la esquina")}
                {place(TimerLayout::Full, "completa", "full", "Ponerlo a pantalla completa")}
                {hide}
                <button
                    data-detener=""
                    title="Lo para y lo saca de la pantalla"
                    on:click=move |_| dispatch(Action::TimerStop { id: id.get_value() })
                >
                    "Detener"
                </button>
            </div>
        }
    };
    v! {
        <div class="running" id="en-marcha" role="group" aria-label="Temporizadores en marcha" hidden=is_empty>
            {move || ids.get().into_iter().map(row).collect_view()}
        </div>
    }
}
