//! Lo que le piden al programa sus pantallas y los celulares, por nombre ("songs.list").

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ceflyrics_core::api::{AppInfo, SongSearch};
use ceflyrics_core::keys::parse_key_buttons;
use ceflyrics_core::lan::parse_port;
use ceflyrics_core::media::MEDIA_EXTENSIONS;
use ceflyrics_core::state::Action;
use ceflyrics_core::timers::{ShownTimer, TimerLayout, TimerRun, create_timer_run, remaining_ms};
use ceflyrics_store::bible::{BibleService, FAVORITE_KEY};
use ceflyrics_store::bible_import::{BIBLE_EXTENSIONS, BibleImporter};
use ceflyrics_store::settings::{KEY_BUTTONS_KEY, read_setting_value, write_setting, write_setting_owned};
use ceflyrics_store::shortcuts::ShortcutService;
use ceflyrics_store::song_import::{SONG_EXTENSIONS, SongImporter, holyrics_entries};
use ceflyrics_store::song_search::search_songs;
use ceflyrics_store::songs::SongService;
use ceflyrics_store::themes::ThemeService;
use ceflyrics_store::timers::TimerService;
use rusqlite::Connection;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tauri_plugin_dialog::DialogExt;

use crate::app::{App, now_ms};
use crate::{copies, song_sources, updates, windows};

type Answer = Result<Value, String>;

/// Lo único que puede pedir un celular. El resto es de la PC.
pub const PHONE_METHODS: &[&str] = &[
    "bible.list",
    "bible.books",
    "bible.chapter",
    "bible.chapter-verse-ids",
    "bible.verse",
    "bible.search",
    "songs.list",
    "songs.get",
    "media.list",
    "shortcuts.list",
    "shortcuts.add",
    "shortcuts.remove",
    "shortcuts.reorder",
    "timers.list",
    "timers.save",
    "timers.start",
    "timers.pause",
    "timers.show",
    "themes.list",
    "themes.assignment",
    "keys.list",
];

const LAYOUT_KEY: &str = "console.layout";
const SEARCH_TIME: Duration = Duration::from_secs(120);
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

fn ok(value: impl Serialize) -> Answer {
    serde_json::to_value(value).map_err(text)
}

fn text(error: impl ToString) -> String {
    error.to_string()
}

fn arg<T: DeserializeOwned>(args: &[Value], index: usize) -> Result<T, String> {
    let value = args.get(index).cloned().unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|_| "Pedido inválido".to_string())
}

// Un id puede llegar como número o como texto.
fn id(args: &[Value]) -> Result<i64, String> {
    match args.first() {
        Some(Value::String(text)) => text.parse().map_err(|_| "Pedido inválido".to_string()),
        _ => arg(args, 0),
    }
}

fn shortcuts<T>(
    app: &App,
    db: &Connection,
    run: impl FnOnce(&ShortcutService<'_>) -> ceflyrics_store::Result<T>,
) -> Result<T, String> {
    let (bible, songs, media) = (BibleService::new(db), SongService::new(db), app.media(db));
    run(&ShortcutService::new(db, &bible, &songs, &media)).map_err(text)
}

impl App {
    pub fn call(&self, method: &str, args: &[Value]) -> Answer {
        match method {
            "app.info" => ok(AppInfo { name: "CEFLYRICS".into(), version: env!("CARGO_PKG_VERSION").into() }),
            "update.get" => ok(self.updates.offer()),
            "update.download" => ok(updates::download(self)),
            "update.install" => ok(updates::install(self)),
            "update.dismiss" => ok(updates::dismiss(self)),
            "window.fullscreen" => {
                ok(windows::operator(&self.handle).is_some_and(|window| window.is_fullscreen().unwrap_or(false)))
            }
            "state.get" => ok(self.on_air()),
            "output.info" => ok(windows::output_info(self)),
            "output.toggle" => ok(windows::toggle_output(self)),
            "output.auto" => ok(windows::opens_alone(self)),
            "output.auto-save" => {
                ok(write_setting_owned(&self.db(), windows::AUTO_OUTPUT_KEY, &arg::<bool>(args, 0)?).map_err(text)?)
            }

            "bible.list" => ok(BibleService::new(&self.db()).list().map_err(text)?),
            "bible.favorite-save" => {
                ok(write_setting_owned(&self.db(), FAVORITE_KEY, &arg::<Option<String>>(args, 0)?.unwrap_or_default())
                    .map_err(text)?)
            }
            "bible.books" => ok(BibleService::new(&self.db()).books(&arg::<String>(args, 0)?).map_err(text)?),
            "bible.chapter" | "bible.chapter-verse-ids" => {
                let (code, book, chapter) = (arg::<String>(args, 0)?, arg(args, 1)?, arg(args, 2)?);
                let db = self.db();
                let bible = BibleService::new(&db);
                if method == "bible.chapter" {
                    ok(bible.chapter(&code, book, chapter).map_err(text)?)
                } else {
                    ok(bible.chapter_verse_ids(&code, book, chapter).map_err(text)?)
                }
            }
            "bible.verse" => {
                ok(BibleService::new(&self.db()).verse(&arg::<String>(args, 0)?, arg(args, 1)?).map_err(text)?)
            }
            "bible.search" => {
                let (code, query) = (arg::<String>(args, 0)?, arg::<String>(args, 1)?);
                ok(BibleService::new(&self.db()).search(&code, &query).map_err(text)?)
            }

            "songs.list" => {
                let query = arg::<Option<String>>(args, 0)?.unwrap_or_default();
                ok(SongService::new(&self.db()).list(&query).map_err(text)?)
            }
            "songs.get" => ok(SongService::new(&self.db()).get(id(args)?).map_err(text)?),
            // Los atajos muestran el título y la letra de la canción: también cambian.
            "songs.save" => {
                let id = SongService::new(&self.db()).save(&arg(args, 0)?).map_err(text)?;
                self.changed("songs");
                self.changed("shortcuts");
                ok(id)
            }
            "songs.remove" => {
                SongService::new(&self.db()).remove(id(args)?).map_err(text)?;
                self.changed("songs");
                self.changed("shortcuts");
                ok(())
            }

            "media.list" => ok(self.media(&self.open_db()?).list().map_err(text)?),
            "media.add" => {
                let files = self.pick_files("Agregar fotos y videos", "Fotos y videos", MEDIA_EXTENSIONS)?;
                ok(self.add_files(&files)?)
            }
            "media.rename" => {
                let name = self.media(&self.open_db()?).rename(id(args)?, &arg::<String>(args, 1)?).map_err(text)?;
                self.changed("media");
                self.changed("shortcuts");
                ok(name)
            }
            "media.remove" => {
                let id = id(args)?;
                let removed = self.media(&self.open_db()?).remove(id, || self.cancel_conversion(id));
                // Aunque el archivo no se haya podido borrar, de la lista ya salió.
                self.changed("media");
                self.changed("shortcuts");
                ok(removed.map_err(text)?)
            }

            "themes.list" => ok(ThemeService::new(&self.db()).list().map_err(text)?),
            "themes.assignment" => ok(ThemeService::new(&self.db()).assignment().map_err(text)?),
            "themes.save" => {
                let id = ThemeService::new(&self.db()).save(&arg(args, 0)?).map_err(text)?;
                self.changed("themes");
                ok(id)
            }
            "themes.remove" => {
                ThemeService::new(&self.db()).remove(&arg::<String>(args, 0)?).map_err(text)?;
                self.changed("themes");
                ok(())
            }
            "themes.assign" => {
                ThemeService::new(&self.db()).assign(&arg(args, 0)?).map_err(text)?;
                self.changed("themes");
                ok(())
            }

            "timers.list" => ok(TimerService::new(&self.db()).list().map_err(text)?),
            "timers.save" => {
                let id = TimerService::new(&self.db()).save(&arg(args, 0)?).map_err(text)?;
                self.changed("timers");
                ok(id)
            }
            "timers.remove" => {
                let id = id(args)?;
                self.dispatch(Action::TimerStop { id: id.to_string() });
                TimerService::new(&self.db()).remove(id).map_err(text)?;
                self.changed("timers");
                ok(())
            }
            "timers.start" => ok(self.start_timer(id(args)?)?),
            "timers.pause" => ok(self.pause_timer(id(args)?)),
            "timers.show" => ok(self.toggle_timer(id(args)?, arg(args, 1)?)?),

            // Los atajos muestran la miniatura de su medio, y hacerla puede tardar.
            "shortcuts.list" => ok(shortcuts(self, &self.open_db()?, |list| list.list())?),
            "shortcuts.add" | "shortcuts.add-many" | "shortcuts.remove" | "shortcuts.reorder" => {
                shortcuts(self, &self.open_db()?, |list| match method {
                    "shortcuts.add" => list.add(args.first().and_then(Value::as_str).unwrap_or("")),
                    "shortcuts.add-many" => list.add_many(&arg::<Vec<String>>(args, 0).unwrap_or_default()),
                    "shortcuts.remove" => list.remove(id(args).unwrap_or(0)),
                    _ => list.reorder(&arg::<Vec<i64>>(args, 0).unwrap_or_default()),
                })?;
                self.changed("shortcuts");
                ok(())
            }

            "keys.list" => ok(&*self.keys.lock().unwrap()),
            "keys.save" => {
                let buttons = parse_key_buttons(args.first().unwrap_or(&Value::Null));
                write_setting_owned(&self.db(), KEY_BUTTONS_KEY, &buttons).map_err(text)?;
                *self.keys.lock().unwrap() = buttons.clone();
                self.emit("keys", &buttons);
                self.lan().notify_list("keys");
                ok(buttons)
            }

            // Los tamaños de la consola. Van a la base: lo del navegador se pierde si se cierra enseguida.
            "layout.get" => ok(read_setting_value(&self.db(), LAYOUT_KEY).map_err(text)?),
            "layout.save" => {
                let layout = args.first().filter(|layout| layout.is_object()).ok_or("Falta el diseño")?;
                write_setting(&self.db(), LAYOUT_KEY, layout).map_err(text)?;
                ok(())
            }

            "startup.get" => ok(crate::startup::is_on()),
            "startup.set" => ok(crate::startup::set(arg(args, 0)?)?),

            "data.export" => {
                let name = format!("CEFLYRICS-datos-{}.ceflyrics", chrono::Local::now().format("%Y-%m-%d"));
                match self.pick_target("Exportar datos", &name) {
                    Some(file) => ok(self.export_to(&file)?),
                    None => canceled(),
                }
            }
            "data.import" => match self.pick_files("Importar datos", "Datos de CEFLYRICS", &["ceflyrics"])?.first() {
                Some(file) => ok(self.import_from(file)?),
                None => canceled(),
            },
            "backup.get" => ok(copies::status(self)?),
            "backup.set" => ok(copies::turn(self, arg(args, 0)?)?),
            "backup.now" => ok(copies::copy(self)?),
            "backup.folder" => match self.pick_folder("Elegí dónde guardar las copias") {
                Some(folder) => ok(copies::move_to(self, folder)?),
                None => canceled(),
            },
            "data.import-songs" => {
                let files =
                    self.pick_files("Importar canciones", "Canciones (TXT, OpenLyrics y Holyrics)", &SONG_EXTENSIONS)?;
                if files.is_empty() {
                    return canceled();
                }
                let result = SongImporter::new(&SongService::new(&self.open_db()?)).import(&files).map_err(text)?;
                self.changed("songs");
                ok(result)
            }
            "data.search-songs" => {
                let roots = self.test_answer().unwrap_or_else(song_sources::places);
                let db = self.open_db()?;
                let songs = SongService::new(&db);
                let mut told = Instant::now();
                let tell = |folders| {
                    if told.elapsed() > PROGRESS_EVERY {
                        told = Instant::now();
                        self.emit("songs-search", &folders);
                    }
                };
                let (found, complete) =
                    search_songs(&SongImporter::new(&songs), roots, Instant::now() + SEARCH_TIME, tell)
                        .map_err(text)?;
                ok(SongSearch { found, complete, holyrics: song_sources::has_holyrics() })
            }
            "data.import-found" => {
                let files = arg::<Vec<PathBuf>>(args, 0)?;
                let result = SongImporter::new(&SongService::new(&self.open_db()?)).import(&files).map_err(text)?;
                self.changed("songs");
                ok(result)
            }
            "data.import-holyrics" => {
                let port = parse_port(args.first()).ok_or("El puerto es un número, como 8091.")?;
                let songs = song_sources::holyrics_songs(port, arg::<String>(args, 1)?.trim())?;
                let entries = holyrics_entries(&songs.iter().collect::<Vec<_>>());
                let result =
                    SongImporter::new(&SongService::new(&self.open_db()?)).import_entries(entries).map_err(text)?;
                self.changed("songs");
                ok(result)
            }
            "data.export-songs" => match self.pick_folder("Elegí la carpeta para las canciones") {
                Some(folder) => {
                    ok(SongImporter::new(&SongService::new(&self.open_db()?)).export(&folder).map_err(text)?)
                }
                None => canceled(),
            },
            "data.import-bible" => {
                let (code, name) = (arg::<String>(args, 0)?, arg::<String>(args, 1)?);
                let files = self.pick_files("Importar Biblia", "Biblia (XML y USFM)", &BIBLE_EXTENSIONS)?;
                if files.is_empty() {
                    return canceled();
                }
                ok(BibleImporter::new(&self.open_db()?).import(&files, &code, &name).map_err(text)?)
            }
            "data.remove-bible" => {
                ok(BibleImporter::new(&self.open_db()?).remove(&arg::<String>(args, 0)?).map_err(text)?)
            }

            "lan.info" => ok(self.lan().info()),
            "lan.set-port" => {
                if let Some(port) = parse_port(args.first()) {
                    tauri::async_runtime::block_on(self.lan().set_port(port));
                }
                ok(())
            }
            "lan.set-enabled" => {
                tauri::async_runtime::block_on(self.lan().set_enabled(arg(args, 0)?));
                ok(())
            }
            "lan.set-sound" => ok(self.lan().set_sound(arg(args, 0)?)),
            "lan.renew-pin" => ok(self.lan().renew_pin()),
            "lan.unlink" => ok(self.lan().unlink(id(args)?)),
            "lan.revoke-always" => ok(self.lan().set_always(id(args)?, false)),
            "lan.answer" => ok(self.lan().answer(id(args)?, arg(args, 1)?)),
            _ => Err(format!("No existe {method}")),
        }
    }

    fn run_of(&self, id: i64) -> Option<TimerRun> {
        self.on_air().timers.into_iter().find(|run| run.id == id.to_string())
    }

    // Siempre con la hora de esta PC: el reloj del celular puede estar corrido.
    fn start_timer(&self, id: i64) -> Result<(), String> {
        let now = now_ms();
        let run = match self.run_of(id) {
            Some(run) if run.ends_at.is_none() => Some(TimerRun { ends_at: Some(now + run.remaining_ms), ..run }),
            _ => {
                let db = self.db();
                let themes = ThemeService::new(&db);
                let song = themes.assignment().map_err(text)?.song;
                let theme = themes.list().map_err(text)?.into_iter().find(|entry| entry.id == song);
                let timers = TimerService::new(&db).list().map_err(text)?;
                let timer = timers.into_iter().find(|timer| timer.id == id);
                timer.and_then(|timer| create_timer_run(&timer, now, theme.map(|entry| entry.theme)))
            }
        };
        if let Some(run) = run {
            self.dispatch(Action::TimerRun { run });
        }
        Ok(())
    }

    fn pause_timer(&self, id: i64) {
        if let Some(run) = self.run_of(id) {
            let remaining_ms = remaining_ms(&run, now_ms());
            self.dispatch(Action::TimerRun { run: TimerRun { ends_at: None, remaining_ms, ..run } });
        }
    }

    fn toggle_timer(&self, id: i64, layout: TimerLayout) -> Result<(), String> {
        let shown = ShownTimer { id: id.to_string(), layout };
        if self.on_air().shown_timer.as_ref() == Some(&shown) {
            self.dispatch(Action::TimerHide);
            return Ok(());
        }
        if self.run_of(id).is_none() {
            self.start_timer(id)?;
        }
        self.dispatch(Action::TimerShow { id: shown.id, layout });
        Ok(())
    }

    // En las pruebas nadie puede tocar un diálogo de Windows: contesta un archivo con una ruta por renglón.
    fn test_answer(&self) -> Option<Vec<PathBuf>> {
        let file = std::env::var_os("CEF_DIALOG_ANSWER")?;
        let answer = std::fs::read_to_string(file).unwrap_or_default();
        Some(answer.lines().filter(|line| !line.is_empty()).map(PathBuf::from).collect())
    }

    fn dialog(&self, title: &str) -> tauri_plugin_dialog::FileDialogBuilder<tauri::Wry> {
        let dialog = self.handle.dialog().file().set_title(title);
        match windows::operator(&self.handle) {
            Some(window) => dialog.set_parent(&window),
            None => dialog,
        }
    }

    fn pick_files(&self, title: &str, name: &str, extensions: &[&str]) -> Result<Vec<PathBuf>, String> {
        if let Some(files) = self.test_answer() {
            return Ok(files);
        }
        let dialog = self.dialog(title).add_filter(name, extensions);
        // Todo lo que se importa acepta varios archivos, salvo la copia entera.
        let files = if extensions == ["ceflyrics"] {
            dialog.blocking_pick_file().map(|file| vec![file])
        } else {
            dialog.blocking_pick_files()
        };
        files.unwrap_or_default().into_iter().map(|file| file.into_path().map_err(text)).collect()
    }

    fn pick_target(&self, title: &str, name: &str) -> Option<PathBuf> {
        if let Some(files) = self.test_answer() {
            return files.into_iter().next();
        }
        let dialog = self.dialog(title).set_file_name(name).add_filter("Datos de CEFLYRICS", &["ceflyrics"]);
        dialog.blocking_save_file()?.into_path().ok()
    }

    fn pick_folder(&self, title: &str) -> Option<PathBuf> {
        if let Some(files) = self.test_answer() {
            return files.into_iter().next();
        }
        self.dialog(title).blocking_pick_folder()?.into_path().ok()
    }
}

fn canceled() -> Answer {
    Ok(json!({ "canceled": true }))
}
