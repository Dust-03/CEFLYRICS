//! Los tamaños de las partes de la consola y lo que está oculto. La pantalla al aire usa lo que queda.

use serde::{Deserialize, Serialize};

/// Lo que se agranda y se achica arrastrando.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Panel,
    Side,
    Film,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub panel: f64,
    /// Ancho de la columna de la vista previa, y de cada diapositiva de la tira. En 0, ocultas.
    pub side: f64,
    pub film: f64,
    /// Si se ven el panel, la barra de arriba y el menú.
    pub open: bool,
    pub top: bool,
    pub menu: bool,
    /// La sala toma el color de lo que está al aire.
    pub tint: bool,
    /// Cómo estaba todo antes de "Solo pantalla".
    pub before: Option<Box<Layout>>,
}

impl Default for Layout {
    fn default() -> Self {
        Self { panel: 420.0, side: 212.0, film: 142.0, open: true, top: true, menu: true, tint: true, before: None }
    }
}

const SIDE_MIN: f64 = 180.0;
const PANEL_MIN: f64 = 300.0;
const FILM_MIN: f64 = 96.0;
const FILM_MAX: f64 = 340.0;
const STEP: f64 = 24.0;

fn clamp(value: f64, (min, max): (f64, f64)) -> f64 {
    value.min(max).max(min).round()
}

impl Layout {
    fn size(&mut self, part: Part) -> &mut f64 {
        match part {
            Part::Panel => &mut self.panel,
            Part::Side => &mut self.side,
            Part::Film => &mut self.film,
        }
    }

    /// Lo mínimo y lo máximo que puede medir en esa ventana, dejándole lugar a la pantalla al aire.
    pub fn limits(&self, part: Part, (width, height): (f64, f64)) -> (f64, f64) {
        let free = width - 348.0;
        let side_max = (free - if self.open { PANEL_MIN } else { 0.0 }).clamp(SIDE_MIN, 440.0);
        match part {
            Part::Side => (SIDE_MIN, side_max),
            Part::Film => (FILM_MIN, ((height - 376.0) * 16.0 / 9.0).clamp(FILM_MIN, FILM_MAX)),
            Part::Panel => {
                let side = if self.side > 0.0 { clamp(self.side, (SIDE_MIN, side_max)) } else { 0.0 };
                (PANEL_MIN, (free - side).max(PANEL_MIN))
            }
        }
    }

    /// Lo que mide de verdad en esa ventana; 0 si está oculta.
    pub fn shown(&self, part: Part, window: (f64, f64)) -> f64 {
        let (value, visible) = match part {
            Part::Panel => (self.panel, self.open),
            Part::Side => (self.side, self.side > 0.0),
            Part::Film => (self.film, self.film > 0.0),
        };
        if visible { clamp(value, self.limits(part, window)) } else { 0.0 }
    }

    /// Muy chico se oculta; el agarre queda para volver a sacarlo.
    pub fn resize(&mut self, part: Part, value: f64, window: (f64, f64)) {
        let limits = self.limits(part, window);
        let hide = value < limits.0 * 0.7;
        if part == Part::Panel {
            self.open = !hide;
        }
        if !hide {
            *self.size(part) = clamp(value, limits);
        } else if part != Part::Panel {
            *self.size(part) = 0.0;
        }
    }

    /// Una flecha del teclado: de a poco, y del mínimo a oculto o al revés.
    pub fn nudge(&mut self, part: Part, grow: bool, window: (f64, f64)) {
        let now = self.shown(part, window);
        let min = self.limits(part, window).0;
        let next = match (now == 0.0, grow) {
            (true, true) => min,
            (true, false) => return,
            (false, true) => now + STEP,
            (false, false) if now <= min => 0.0,
            (false, false) => (now - STEP).max(min),
        };
        self.resize(part, next, window);
    }

    pub fn reset(&mut self, part: Part) {
        *self.size(part) = *Self::default().size(part);
        if part == Part::Panel {
            self.open = true;
        }
    }

    /// Solo queda la pantalla al aire.
    pub fn is_bare(&self) -> bool {
        !self.open && !self.top && !self.menu && self.side == 0.0 && self.film == 0.0
    }

    /// "Solo pantalla" y su vuelta: devuelve todo como estaba o, si se fue ocultando a mano, como de fábrica.
    pub fn toggle_bare(&mut self) {
        let tint = self.tint;
        if self.is_bare() {
            *self = self.before.take().map(|before| *before).unwrap_or_default();
        } else {
            let before = Self { before: None, ..self.clone() };
            *self = Self {
                side: 0.0,
                film: 0.0,
                open: false,
                top: false,
                menu: false,
                before: Some(Box::new(before)),
                ..self.clone()
            };
        }
        self.tint = tint;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: (f64, f64) = (1280.0, 800.0);

    #[test]
    fn muy_chico_se_oculta_y_nunca_tapa_la_pantalla_al_aire() {
        let mut layout = Layout::default();
        layout.resize(Part::Panel, 5000.0, WINDOW);
        assert_eq!(layout.shown(Part::Panel, WINDOW), 1280.0 - 348.0 - 212.0);
        layout.resize(Part::Panel, 250.0, WINDOW);
        assert_eq!(layout.shown(Part::Panel, WINDOW), 300.0);
        layout.resize(Part::Panel, 100.0, WINDOW);
        assert!(!layout.open);
        assert_eq!(layout.shown(Part::Panel, WINDOW), 0.0);
        layout.resize(Part::Side, 20.0, WINDOW);
        assert_eq!(layout.side, 0.0);
        // En una ventana más chica entra igual, sin perder el tamaño elegido.
        let layout = Layout { panel: 700.0, ..Layout::default() };
        assert_eq!(layout.shown(Part::Panel, (960.0, 600.0)), 400.0);
        assert_eq!(layout.panel, 700.0);
    }

    #[test]
    fn las_flechas_pasan_del_minimo_a_oculto_y_vuelven() {
        let mut layout = Layout { film: 100.0, ..Layout::default() };
        layout.nudge(Part::Film, false, WINDOW);
        assert_eq!(layout.film, 96.0);
        layout.nudge(Part::Film, false, WINDOW);
        assert_eq!(layout.film, 0.0);
        layout.nudge(Part::Film, true, WINDOW);
        assert_eq!(layout.film, 96.0);
        layout.reset(Part::Film);
        assert_eq!(layout.film, 142.0);
    }

    #[test]
    fn solo_pantalla_devuelve_todo_como_estaba() {
        let start = Layout { panel: 555.0, side: 0.0, menu: false, ..Layout::default() };
        let mut layout = start.clone();
        layout.toggle_bare();
        assert!(layout.is_bare());
        let saved = serde_json::to_string(&layout).unwrap();
        let mut layout: Layout = serde_json::from_str(&saved).unwrap();
        layout.toggle_bare();
        assert_eq!(layout, start);
        // Ocultando de a una no hay adónde volver: queda como de fábrica.
        let mut layout = Layout { side: 0.0, film: 0.0, open: false, top: false, menu: false, ..Layout::default() };
        layout.toggle_bare();
        assert_eq!(layout, Layout::default());
        // Un dato guardado de otra versión no rompe nada.
        assert_eq!(serde_json::from_str::<Layout>("{}").unwrap(), Layout::default());
    }
}
