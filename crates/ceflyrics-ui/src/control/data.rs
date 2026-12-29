//! Subir fotos y videos, y exportar o importar todo. La PC tiene que dar permiso, y responde con un pase.

use ceflyrics_core::api::DataCounts;
use ceflyrics_core::lan::MAX_MEDIA_FILES;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};
use web_sys::HtmlInputElement;

use super::connection::{Connection, post};
use super::remote::Phone;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-remoto", $($t)* } }; }

/// Toma lo elegido y vacía el campo, para poder elegir lo mismo de nuevo.
fn take_files(input: &HtmlInputElement) -> Vec<web_sys::File> {
    let files = input.files().map(|list| (0..list.length()).filter_map(|index| list.get(index)).collect());
    input.set_value("");
    files.unwrap_or_default()
}

async fn ask_ticket(connection: Connection, args: Value) -> Result<String, &'static str> {
    let answer = connection.call::<Value>("data.request", args).await;
    let answer = answer.ok_or("La PC no respondió. Probá de nuevo.")?;
    answer["ticket"].as_str().map(String::from).ok_or("La PC no dio permiso.")
}

// Desde el celular se suben solo fotos y videos; la PC da permiso y los vuelve a revisar.
pub fn upload_files(phone: Phone, input: &HtmlInputElement) {
    let files = take_files(input);
    let note = phone.upload_note;
    if files.is_empty() {
        return;
    }
    if files.len() as i64 > MAX_MEDIA_FILES {
        note.set(format!("Elegí hasta {MAX_MEDIA_FILES} archivos por vez."));
        return;
    }
    let videos = files.iter().filter(|file| file.type_().starts_with("video/")).count();
    let bytes = files.iter().map(|file| file.size()).sum::<f64>() as i64;
    note.set("Esperando permiso en la PC…".into());
    spawn_local(async move {
        let detail = json!({ "images": files.len() - videos, "videos": videos, "bytes": bytes });
        let ticket = match ask_ticket(phone.connection, json!(["media", detail])).await {
            Ok(ticket) => ticket,
            Err(error) => return note.set(error.into()),
        };
        let (mut added, mut rejected) = (0, 0);
        for (index, file) in files.iter().enumerate() {
            note.set(format!("Subiendo {} de {}…", index + 1, files.len()));
            let name = String::from(js_sys::encode_uri_component(&file.name()));
            let headers = [("X-Ticket", ticket.as_str()), ("X-File-Name", name.as_str())];
            match post("/api/medios", &headers, file).await {
                Some((200, answer)) if answer["added"].as_i64().unwrap_or(0) > 0 => added += 1,
                _ => rejected += 1,
            }
        }
        let first = match added {
            0 => String::new(),
            1 => "Se agregó 1 archivo.".into(),
            _ => format!("Se agregaron {added} archivos."),
        };
        let second = if rejected > 0 {
            format!(
                "{rejected} no se pudieron agregar: solo fotos (JPG, PNG, WebP, GIF) y videos (MP4, MOV, WebM) que no estén vacíos."
            )
        } else {
            String::new()
        };
        note.set(format!("{first} {second}"));
        phone.load_media().await;
    });
}

#[component]
pub fn UploadNote(#[prop(optional)] status: bool) -> impl IntoView {
    let phone = expect_context::<Phone>();
    move || {
        let note = phone.upload_note.get();
        (!note.is_empty()).then(|| v! { <p class="upload-note" role=status.then_some("status")>{note}</p> })
    }
}

fn counted(counts: &DataCounts) -> String {
    let n = |count: i64, one: &str, many: &str| format!("{count} {}", if count == 1 { one } else { many });
    format!(
        "Listo: {}, {}, {} y {}. La PC ya tiene los datos nuevos.",
        n(counts.songs, "canción", "canciones"),
        n(counts.media, "medio", "medios"),
        n(counts.themes, "estilo", "estilos"),
        n(counts.bibles, "biblia", "biblias"),
    )
}

#[component]
pub fn Data() -> impl IntoView {
    let phone = expect_context::<Phone>();
    // El tono es la clase del aviso: wait, ok o bad.
    let note = phone.data_note;
    let busy = phone.data_busy;
    let import_file = RwSignal::new_local(None::<web_sys::File>);
    let has_file = Memo::new(move |_| import_file.with(Option::is_some));

    let ask_pc = move |action: &'static str| async move {
        note.set(Some(("wait", "Esperando permiso en la PC…".into())));
        let ticket = ask_ticket(phone.connection, json!([action])).await;
        ticket.map_err(|error| note.set(Some(("bad", error.into())))).ok()
    };
    let export_all = move |_| {
        busy.set(true);
        spawn_local(async move {
            if let Some(ticket) = ask_pc("export").await {
                let ticket = String::from(js_sys::encode_uri_component(&ticket));
                let _ = window().location().set_href(&format!("/api/datos/exportar?ticket={ticket}"));
                note.set(Some(("ok", "Descargando la copia: queda en la carpeta Descargas del celular.".into())));
            }
            busy.set(false);
        });
    };
    let import_all = move |_| {
        let Some(file) = import_file.get_untracked() else { return };
        import_file.set(None);
        busy.set(true);
        spawn_local(async move {
            if let Some(ticket) = ask_pc("import").await {
                note.set(Some(("wait", "Enviando la copia a la PC…".into())));
                let answer = post("/api/datos/importar", &[("X-Ticket", &ticket)], &file).await;
                note.set(Some(match answer {
                    Some((200, answer)) => match serde_json::from_value::<DataCounts>(answer) {
                        Ok(counts) => ("ok", counted(&counts)),
                        Err(_) => ("bad", "La PC no pudo importar la copia.".into()),
                    },
                    Some((_, answer)) => {
                        ("bad", answer["error"].as_str().unwrap_or("La PC no pudo importar la copia.").into())
                    }
                    None => ("bad", "Se cortó la conexión con la PC antes de terminar.".into()),
                }));
                phone.load_lists().await;
            }
            busy.set(false);
        });
    };
    let import = move || {
        if has_file.get() {
            let name = import_file.with(|file| file.as_ref().map(|file| file.name()).unwrap_or_default());
            v! {
                <p id="control-importar-confirmar" class="confirm">{format!("¿Reemplazar todo lo de la PC por {name}?")}</p>
                <div class="stepper">
                    <button id="control-importar-no" on:click=move |_| import_file.set(None)>"Cancelar"</button>
                    <button id="control-importar-si" class="live" on:click=import_all>"Sí, importar"</button>
                </div>
            }
            .into_any()
        } else {
            v! {
                <label class="pick-file" class:disabled=busy>
                    "Elegir copia… "
                    <input
                        id="control-importar"
                        type="file"
                        accept=".ceflyrics"
                        on:change:target=move |event| {
                            import_file.set(take_files(&event.target()).into_iter().next());
                            note.set(None);
                        }
                        disabled=busy
                        hidden
                    />
                </label>
            }
            .into_any()
        }
    };

    v! {
        <section id="control-datos" class="data">
            <h2>"Datos de la PC"</h2>
            <p class="hint">
                "Cada vez la PC pregunta si da permiso, salvo que elijan \"Permitir siempre\" para este celular."
            </p>
            <div class="data-card">
                <h3>"Importar fotos y videos"</h3>
                <p>"Suma fotos y videos de este celular a los medios de la PC. No se borra nada."</p>
                <label class="pick-file">
                    "Elegir fotos o videos… "
                    <input
                        id="control-datos-medios"
                        type="file"
                        accept="image/*,video/*"
                        multiple
                        on:change:target=move |event| upload_files(phone, &event.target())
                        hidden
                    />
                </label>
                <UploadNote status=true />
            </div>
            <div class="data-card">
                <h3>"Exportar todo"</h3>
                <p>
                    "Baja a este celular una copia de las canciones, medios, estilos, cuentas regresivas, atajos, botones de salida y biblias importadas."
                </p>
                <button id="control-exportar" class="primary" disabled=busy on:click=export_all>"Exportar todo"</button>
            </div>
            <div class="data-card import">
                <h3>"Importar todo"</h3>
                <p>
                    "Manda una copia .ceflyrics que " <strong>"reemplaza"</strong>
                    " todo lo de la PC. Lo que hay ahora en la PC se pierde."
                </p>
                {import}
            </div>
            {move || note.get().map(|(tone, text)| v! {
                <p id="control-datos-estado" class=format!("data-note {tone}") role="status">{text}</p>
            })}
        </section>
    }
}
