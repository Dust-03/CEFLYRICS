//! Lo que ven las teles y los celulares de la red. Port de `src/main/lan-server.ts` y
//! `src/main/lan-control.ts`: mismos puertos, rutas y mensajes, porque las teles y la app del celular
//! ya instaladas tienen que seguir andando.

mod control;
mod server;

use std::path::{Path, PathBuf};

use ceflyrics_core::api::{DataCounts, MediaAddResult};
use ceflyrics_core::lan::{LanDataRequest, LanInfo};
use ceflyrics_core::state::OnAirState;
use serde_json::Value;

pub use server::{LanOptions, LanServer};

/// Lo que el servidor le pide al programa. Las llamadas pueden tardar: se hacen fuera de la red.
pub trait LanHost: Send + Sync + 'static {
    fn state(&self) -> OnAirState;
    fn dispatch(&self, action: &Value);
    /// Lo que puede pedir un celular vinculado ("songs.list", "timers.start"…). None: no existe.
    fn call(&self, method: &str, args: &[Value]) -> Option<Result<Value, String>>;
    fn read_setting(&self, key: &str) -> Option<Value>;
    fn write_setting(&self, key: &str, value: Value);
    fn media_file(&self, name: &str) -> Option<PathBuf>;
    fn add_media(&self, file: &Path) -> Result<MediaAddResult, String>;
    fn export_data(&self, target: &Path) -> Result<DataCounts, String>;
    fn import_data(&self, source: &Path) -> Result<DataCounts, String>;
    fn on_change(&self, info: LanInfo);
    /// Muestra en la PC el pedido de un celular para exportar, importar o mandar medios.
    fn ask_permission(&self, request: LanDataRequest);
}
