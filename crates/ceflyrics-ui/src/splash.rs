//! La animación del logo al abrir. El logo es un trazado con el círculo, la paloma y "cef", y uno por
//! cada letra de "lyrics": se separan sus partes para animarlas una por una, sin otra copia del dibujo.

use leptos::html;
use leptos::prelude::*;
use serde_json::json;

use crate::common::animate;

const LOGO: &str = include_str!("../../../assets/logo-ceflyrics.svg");

struct Logo {
    ring: String,
    dove: String,
    cef: String,
    letters: Vec<String>,
}

fn logo_parts() -> Logo {
    let mut paths = LOGO.split(" d=\"").skip(1).filter_map(|rest| rest.split('"').next());
    let mark: Vec<String> = paths.next().unwrap_or("").split('M').skip(1).map(|part| format!("M{part}")).collect();
    Logo {
        ring: mark[0].clone(),
        dove: mark[1..6].concat(),
        cef: mark[6..].concat(),
        letters: paths.map(String::from).collect(),
    }
}

const SHOULDER: (f64, f64) = (2290.0, 560.0);
const WING_TIP: (f64, f64) = (2130.0, 250.0);
// De acá a la derecha está la cabeza, que no se mueve.
const HEAD_X: f64 = 2430.0;
const NECK_WIDTH: f64 = 130.0;

fn smooth(value: f64) -> f64 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// Cuánto acompaña cada punto al ala: nada en el hombro y la cabeza, todo en la punta.
fn wing_weight(x: f64, y: f64) -> f64 {
    let (wing_x, wing_y) = (WING_TIP.0 - SHOULDER.0, WING_TIP.1 - SHOULDER.1);
    let along = ((x - SHOULDER.0) * wing_x + (y - SHOULDER.1) * wing_y) / (wing_x * wing_x + wing_y * wing_y);
    smooth(along) * smooth((HEAD_X - x) / NECK_WIDTH)
}

fn bend(x: f64, y: f64, degrees: f64) -> (f64, f64) {
    let (sin, cos) = (degrees * wing_weight(x, y)).to_radians().sin_cos();
    let (dx, dy) = (x - SHOULDER.0, y - SHOULDER.1);
    let round = |value: f64| (value * 10.0).round() / 10.0;
    (round(SHOULDER.0 + dx * cos - dy * sin), round(SHOULDER.1 + dx * sin + dy * cos))
}

// La paloma con el ala doblada esos grados. Se dobla el dibujo en vez de cortarlo, así no se abren
// huecos, y como los comandos del trazado no cambian, el navegador puede pasar de una pose a otra.
fn dove_pose(dove: &str, degrees: f64) -> String {
    let mut pose = String::with_capacity(dove.len());
    let mut first: Option<f64> = None;
    let mut rest = dove;
    while let Some(ch) = rest.chars().next() {
        let length = rest.find(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-')).unwrap_or(rest.len());
        if length == 0 {
            // Los números van de a dos: x, un espacio, y.
            if first.is_none() || ch != ' ' {
                pose.push(ch);
            }
            rest = &rest[ch.len_utf8()..];
            continue;
        }
        let number: f64 = rest[..length].parse().unwrap_or(0.0);
        rest = &rest[length..];
        match first.take() {
            None => first = Some(number),
            Some(x) => {
                let (x, y) = bend(x, number, degrees);
                pose += &format!("{x} {y}");
            }
        }
    }
    pose
}

// Aletea en la vuelta y, al posarse, cada vez menos hasta plegar el ala como en el logo.
const WING_BEATS: [f64; 22] = [
    0.0, -62.0, 10.0, -62.0, 10.0, -62.0, 10.0, -62.0, 10.0, -62.0, 10.0, -62.0, 10.0, -62.0, 10.0, -62.0, 10.0, -44.0,
    7.0, -24.0, 4.0, 0.0,
];
const FLAP_MS: u32 = 2550;

// Polvo en el haz del proyector: lugar en la pantalla (%), tamaño (px) y espera (ms).
const DUST: [(u32, u32, u32, u32); 12] = [
    (44, 30, 3, 500),
    (56, 24, 2, 900),
    (50, 62, 4, 300),
    (38, 70, 3, 1100),
    (62, 66, 2, 600),
    (47, 82, 3, 200),
    (69, 84, 4, 1200),
    (31, 88, 2, 700),
    (58, 44, 3, 1400),
    (41, 50, 2, 1000),
    (53, 12, 2, 400),
    (64, 54, 3, 800),
];

fn drawing(logo: &Logo) -> String {
    let Logo { ring, dove, cef, letters } = logo;
    let s = "s-inicio";
    let outlines: String = letters.iter().map(|letter| format!(r#"<path class="{s}" d="{letter}"/>"#)).collect();
    let rising: String = letters
        .iter()
        .enumerate()
        .map(|(index, letter)| format!(r#"<path class="white letter {s}" style="--order: {index}" d="{letter}"/>"#))
        .collect();
    // El recorte del brillo es geométrico y no una máscara: con máscara, sus bordes dejaban rayitas sueltas.
    format!(
        r##"<defs>
<mask id="inicio-pincel" maskUnits="userSpaceOnUse" x="-300" y="-300" width="3400" height="3400"><path class="brush {s}" d="M2381 659A1230 1230 0 1 1 2118 410" pathLength="1"/></mask>
<linearGradient id="inicio-borde"><stop offset="0.85" stop-color="#fff"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient>
<mask id="inicio-escritura" maskUnits="userSpaceOnUse" x="0" y="0" width="6281" height="2828"><rect class="wipe {s}" x="300" y="0" width="3000" height="2828" fill="url(#inicio-borde)"/></mask>
<clipPath id="inicio-todo"><path d="{ring}"/><path d="{dove}" clip-rule="evenodd"/><path d="{cef}" clip-rule="evenodd"/>{outlines}</clipPath>
<radialGradient id="inicio-cometa"><stop offset="0" stop-color="#ffedc9" stop-opacity="0.9"/><stop offset="1" stop-color="#ffd38a" stop-opacity="0"/></radialGradient>
<linearGradient id="inicio-brillo"><stop offset="0" stop-color="#ffd38a" stop-opacity="0"/><stop offset="0.5" stop-color="#ffd38a"/><stop offset="1" stop-color="#ffd38a" stop-opacity="0"/></linearGradient>
</defs>
<path class="gold {s}" d="{ring}" mask="url(#inicio-pincel)"/>
<g mask="url(#inicio-escritura)"><path class="white {s}" d="{cef}" fill-rule="evenodd"/></g>
<circle class="pulse {s}" cx="2367" cy="559" r="260"/>
<g class="orbit {s}"><g class="flight {s}"><circle class="comet {s}" cx="2367" cy="559" r="560" fill="url(#inicio-cometa)"/><path class="gold {s}" d="{dove}" fill-rule="evenodd"/></g></g>
{rising}
<g clip-path="url(#inicio-todo)"><rect class="shine {s}" x="-1600" y="-800" width="1500" height="4400" fill="url(#inicio-brillo)"/></g>"##
    )
}

/// No frena a nadie: los clics y el teclado pasan a la pantalla, y cualquiera de los dos la saltea.
#[component]
pub fn Splash() -> impl IntoView {
    let still =
        window().match_media("(prefers-reduced-motion: reduce)").ok().flatten().is_some_and(|query| query.matches());
    let done = RwSignal::new(still);
    let skipped = RwSignal::new(false);
    window_event_listener(leptos::ev::pointerdown, move |_| skipped.set(true));
    window_event_listener(leptos::ev::keydown, move |_| skipped.set(true));

    let logo = logo_parts();
    let picture = drawing(&logo);
    let node = NodeRef::<html::Div>::new();
    Effect::new(move |_| {
        let Some(node) = node.get() else { return };
        let Ok(Some(dove)) = node.query_selector(".orbit path") else { return };
        let frames: Vec<_> = WING_BEATS
            .iter()
            .map(|degrees| json!({ "d": format!("path(\"{}\")", dove_pose(&logo.dove, *degrees)) }))
            .collect();
        let options = json!({ "duration": FLAP_MS, "delay": 300, "easing": "linear" });
        animate(&dove, &json!(frames).to_string(), &options.to_string());
    });

    let dust = move || {
        DUST.map(|(x, y, size, wait)| {
            let place = format!("--x: {x}%; --y: {y}%; --size: {size}px; --wait: {wait}ms");
            view! { <i class="dust s-inicio" style=place></i> }
        })
        .collect_view()
    };
    view! {
        <Show when=move || !done.get()>
            <div
                id="inicio"
                class="splash s-inicio"
                class:skipped=skipped
                aria-hidden="true"
                node_ref=node
                on:animationend=move |event| {
                    let own = event.target() == event.current_target();
                    if own && event.animation_name() != "s-inicio-room" {
                        done.set(true);
                    }
                }
            >
                <div class="beam s-inicio"></div>
                {dust}
                <svg class="logo s-inicio" viewBox="0 0 6281 2828" inner_html=picture.clone()></svg>
            </div>
        </Show>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_logo_se_separa_en_sus_partes_y_el_ala_se_dobla_sin_mover_la_cabeza() {
        let logo = logo_parts();
        assert_eq!(logo.letters.len(), 6);
        assert!(logo.ring.starts_with('M') && logo.cef.starts_with('M'));
        let numbers =
            |path: &str| path.split(|ch: char| ch.is_ascii_alphabetic() || ch == ' ').filter(|n| !n.is_empty()).count();
        let (still, up) = (dove_pose(&logo.dove, 0.0), dove_pose(&logo.dove, -62.0));
        assert_eq!(numbers(&still), numbers(&logo.dove));
        assert_eq!(numbers(&up), numbers(&logo.dove));
        assert_ne!(still, up);
        assert_eq!(bend(2500.0, 600.0, -62.0), (2500.0, 600.0));
    }
}
