//! Mantener apretado y arrastrar para ordenar los atajos, en la barra y en su pestaña.

use ceflyrics_core::api::Shortcut;
use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use leptos::wasm_bindgen::JsCast;
use web_sys::{Element, PointerEvent};

const HOLD_MS: u32 = 250;
const MOVE_TOLERANCE_PX: f64 = 8.0;

/// Pasa un atajo al lugar de otro.
pub fn move_to(list: &mut Vec<Shortcut>, id: i64, target: i64) {
    let position = |id| list.iter().position(|item: &Shortcut| item.id == id);
    if let (Some(from), Some(to)) = (position(id), position(target)) {
        let item = list.remove(from);
        list.insert(to, item);
    }
}

#[derive(Clone, Copy)]
pub struct Reorder {
    /// El atributo de cada tarjeta que lleva su id.
    attribute: &'static str,
    /// Mientras se arrastra, el orden nuevo vive acá; se guarda al soltar.
    pub draft: RwSignal<Option<Vec<Shortcut>>>,
    pub dragging: RwSignal<Option<i64>>,
    /// El clic que llega al soltar no cuenta como clic.
    pub just_dragged: StoredValue<bool>,
    press_at: StoredValue<(i32, i32)>,
    hold: StoredValue<Option<Timeout>, LocalStorage>,
}

impl Reorder {
    pub fn new(attribute: &'static str) -> Self {
        Self {
            attribute,
            draft: RwSignal::new(None),
            dragging: RwSignal::new(None),
            just_dragged: StoredValue::new(false),
            press_at: StoredValue::new((0, 0)),
            hold: StoredValue::new_local(None),
        }
    }

    pub fn press(self, event: &PointerEvent, id: i64, shortcuts: RwSignal<Vec<Shortcut>>) {
        self.just_dragged.set_value(false);
        if event.button() != 0 {
            return;
        }
        let card = event.current_target().and_then(|target| target.dyn_into::<Element>().ok());
        let pointer = event.pointer_id();
        self.press_at.set_value((event.client_x(), event.client_y()));
        self.hold.set_value(Some(Timeout::new(HOLD_MS, move || {
            self.dragging.set(Some(id));
            self.draft.set(Some(shortcuts.get_untracked()));
            if let Some(card) = card {
                let _ = card.set_pointer_capture(pointer);
            }
        })));
    }

    pub fn moved(self, event: &PointerEvent) {
        let (x, y) = (event.client_x(), event.client_y());
        let Some(id) = self.dragging.get_untracked() else {
            let (from_x, from_y) = self.press_at.get_value();
            if f64::from(x - from_x).hypot(f64::from(y - from_y)) > MOVE_TOLERANCE_PX {
                self.hold.set_value(None);
            }
            return;
        };
        let over = document().element_from_point(x as f32, y as f32);
        let card = over.and_then(|over| over.closest(&format!("[{}]", self.attribute)).ok().flatten());
        let target = card.and_then(|card| card.get_attribute(self.attribute)?.parse::<i64>().ok());
        if let Some(target) = target.filter(|target| *target != id) {
            self.draft.update(|draft| {
                if let Some(draft) = draft {
                    move_to(draft, id, target);
                }
            });
        }
    }

    /// El orden que quedó, si se estaba arrastrando. Quien llama lo guarda y después borra el borrador.
    pub fn release(self) -> Option<Vec<i64>> {
        self.hold.set_value(None);
        self.dragging.get_untracked()?;
        self.just_dragged.set_value(true);
        self.dragging.set(None);
        self.draft.with_untracked(|draft| draft.as_ref().map(|list| list.iter().map(|item| item.id).collect()))
    }

    pub fn cancel(self) {
        self.hold.set_value(None);
        self.dragging.set(None);
        self.draft.set(None);
    }
}
