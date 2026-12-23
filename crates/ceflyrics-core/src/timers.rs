//! Temporizadores: de duración ("5 minutos") o hasta una hora ("hasta las 19:00").
//! Port de `src/shared/timers.ts`.

use std::sync::LazyLock;

use chrono::{Days, Local, TimeZone};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::theme::{Theme, parse_theme};
use crate::util::js_slice;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimerConfig {
    pub id: i64,
    pub name: String,
    pub kind: TimerKind,
    pub seconds: i64,
    pub clock: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimerKind {
    Duration,
    Clock,
}

// Un temporizador en marcha. `ends_at` es la hora real en que termina; en pausa es null y lo que
// falta queda en `remaining_ms`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimerRun {
    pub id: String,
    pub label: String,
    pub message: String,
    pub ends_at: Option<f64>,
    pub remaining_ms: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<Theme>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimerLayout {
    Full,
    Corner,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShownTimer {
    pub id: String,
    pub layout: TimerLayout,
}

pub fn remaining_ms(run: &TimerRun, now: f64) -> f64 {
    match run.ends_at {
        None => run.remaining_ms,
        Some(ends_at) => (ends_at - now).max(0.0),
    }
}

pub fn format_remaining(ms: f64) -> String {
    let total = (ms / 1000.0).ceil() as i64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes:02}:{seconds:02}") }
}

fn clock_re() -> &'static Regex {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([01][0-9]|2[0-3]):([0-5][0-9])$").unwrap());
    &RE
}

/// Próxima vez que el reloj local marca esa hora: hoy si todavía no pasó, si no mañana.
/// Devuelve milisegundos desde la época, igual que `Date.getTime()`.
pub fn next_clock_target(clock: &str, now: f64) -> Option<f64> {
    let captures = clock_re().captures(clock)?;
    let hour: u32 = captures.get(1)?.as_str().parse().ok()?;
    let minute: u32 = captures.get(2)?.as_str().parse().ok()?;
    if !now.is_finite() {
        return None;
    }
    let now_dt = Local.timestamp_millis_opt(now as i64).single()?;
    let date = now_dt.date_naive();
    let at = |date: chrono::NaiveDate| -> Option<f64> {
        let naive = date.and_hms_opt(hour, minute, 0)?;
        let target = Local
            .from_local_datetime(&naive)
            .earliest()
            // Hora inexistente por cambio de horario: JS la normaliza; hacemos algo equivalente.
            .or_else(|| Some(Local.from_utc_datetime(&naive)))?;
        Some(target.timestamp_millis() as f64)
    };
    let today = at(date)?;
    if today > now { Some(today) } else { at(date.checked_add_days(Days::new(1))?) }
}

// Pone en marcha un temporizador guardado. None si la hora elegida no es válida.
pub fn create_timer_run(timer: &TimerConfig, now: f64, theme: Option<Theme>) -> Option<TimerRun> {
    let base = |ends_at: Option<f64>, remaining_ms: f64| TimerRun {
        id: timer.id.to_string(),
        label: timer.name.clone(),
        message: timer.message.clone(),
        ends_at,
        remaining_ms,
        theme: theme.clone(),
    };
    if timer.kind == TimerKind::Clock {
        let ends_at = next_clock_target(&timer.clock, now)?;
        return Some(base(Some(ends_at), ends_at - now));
    }
    let ms = timer.seconds as f64 * 1000.0;
    Some(base(Some(now + ms), ms))
}

// Lo que llega por IPC no se da por bueno.
pub fn parse_timer_run(input: &Value) -> Option<TimerRun> {
    let object = input.as_object()?;
    let id = object.get("id")?.as_str()?;
    let label = object.get("label")?.as_str()?;
    let message = object.get("message")?.as_str()?;
    let ends_at = match object.get("endsAt")? {
        Value::Null => None,
        Value::Number(number) => {
            let value = number.as_f64()?;
            if !value.is_finite() {
                return None;
            }
            Some(value)
        }
        _ => return None,
    };
    let remaining = object.get("remainingMs")?.as_f64()?;
    if !remaining.is_finite() || remaining < 0.0 {
        return None;
    }
    let theme = match object.get("theme") {
        None => None,
        Some(value) => Some(parse_theme(value)?),
    };
    Some(TimerRun {
        id: js_slice(id, 40),
        label: js_slice(label, 100),
        message: js_slice(message, 200),
        ends_at,
        remaining_ms: remaining,
        theme,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, Timelike};
    use serde_json::json;

    fn run(id: &str, ends_at: Option<f64>) -> TimerRun {
        TimerRun {
            id: id.into(),
            label: "Culto".into(),
            message: "".into(),
            ends_at,
            remaining_ms: 5000.0,
            theme: None,
        }
    }

    #[test]
    fn formato_de_lo_que_falta() {
        let cases = [
            (0.0, "00:00"),
            (1.0, "00:01"),
            (999.0, "00:01"),
            (1000.0, "00:01"),
            (1001.0, "00:02"),
            (59_500.0, "01:00"),
            (300_000.0, "05:00"),
            (3_600_000.0, "1:00:00"),
            (3_725_000.0, "1:02:05"),
        ];
        for (ms, text) in cases {
            assert_eq!(format_remaining(ms), text, "{ms} ms");
        }
    }

    #[test]
    fn lo_que_falta_sale_de_la_hora_real_y_en_pausa_queda_fijo() {
        assert_eq!(remaining_ms(&run("a", Some(10_000.0)), 4000.0), 6000.0);
        assert_eq!(remaining_ms(&run("a", Some(10_000.0)), 12_000.0), 0.0);
        assert_eq!(remaining_ms(&run("a", None), 999_999.0), 5000.0);
    }

    #[test]
    fn la_hora_objetivo_es_hoy_si_no_paso_y_manana_si_ya_paso() {
        let now_date = Local.with_ymd_and_hms(2026, 11, 3, 18, 30, 0).single().unwrap();
        let now = now_date.timestamp_millis() as f64;
        let target = |clock: &str| {
            next_clock_target(clock, now).map(|ms| Local.timestamp_millis_opt(ms as i64).single().unwrap())
        };
        let hoy = target("19:00").unwrap();
        assert_eq!((hoy.month(), hoy.day(), hoy.hour(), hoy.minute()), (11, 3, 19, 0));
        let manana = target("18:30").unwrap();
        assert_eq!((manana.day(), manana.hour(), manana.minute()), (4, 18, 30));
        let temprano = target("08:00").unwrap();
        assert_eq!((temprano.day(), temprano.hour()), (4, 8));
        assert_eq!(next_clock_target("25:00", now), None);
        assert_eq!(next_clock_target("", now), None);
    }

    #[test]
    fn las_acciones_de_temporizador_invalidas_se_rechazan() {
        assert!(parse_timer_run(&json!({"id": "a"})).is_none());
        let mut base = serde_json::to_value(run("a", Some(10_000.0))).unwrap();
        base["remainingMs"] = json!(-1);
        assert!(parse_timer_run(&base).is_none());
        assert_eq!(
            parse_timer_run(&serde_json::to_value(run("a", Some(10_000.0))).unwrap()),
            Some(run("a", Some(10_000.0)))
        );
        assert!(
            parse_timer_run(
                &json!({"id": "a", "label": "", "message": "", "endsAt": null, "remainingMs": 5, "theme": null})
            )
            .is_none()
        );
    }

    #[test]
    fn crea_un_temporizador_de_duracion() {
        let timer = TimerConfig {
            id: 7,
            name: "Ofrenda".into(),
            kind: TimerKind::Duration,
            seconds: 90,
            clock: "".into(),
            message: "Ofrenda".into(),
        };
        let result = create_timer_run(&timer, 1_000.0, None).unwrap();
        assert_eq!(result.id, "7");
        assert_eq!(result.ends_at, Some(91_000.0));
        assert_eq!(result.remaining_ms, 90_000.0);
    }
}
