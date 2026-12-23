//! Pasa los videos a un formato que lea la tele, de a uno y en segundo plano: la consola sigue
//! usable mientras tanto. Port de `convertVideos` de `src/main/media.ts`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use ceflyrics_core::state::MediaKind;
use rusqlite::{Connection, params};

use crate::Result;
use crate::database::open_database;
use crate::media::MediaService;

pub trait VideoConverter: Send + Sync + 'static {
    fn needs_conversion(&self, file: &Path, ext: &str) -> bool;
    fn convert(&self, file: &Path, output: &Path, cancelled: &AtomicBool) -> Result<()>;
}

#[derive(Default)]
struct Shared {
    converting: Mutex<Option<i64>>,
    finished: Condvar,
    cancelled: AtomicBool,
    stopped: AtomicBool,
}

pub struct VideoQueue {
    shared: Arc<Shared>,
    jobs: Mutex<Sender<Sender<()>>>,
}

struct Worker<C> {
    db: Connection,
    folder: PathBuf,
    converter: C,
    on_change: Box<dyn Fn() + Send>,
    shared: Arc<Shared>,
}

impl VideoQueue {
    // Con su propia conexión a la base: convertir un video tarda minutos y no puede frenar a la consola.
    pub fn start(
        db_file: &Path,
        folder: impl Into<PathBuf>,
        converter: impl VideoConverter,
        on_change: impl Fn() + Send + 'static,
    ) -> Result<Self> {
        let shared = Arc::new(Shared::default());
        let worker = Worker {
            db: open_database(db_file)?,
            folder: folder.into(),
            converter,
            on_change: Box::new(on_change),
            shared: shared.clone(),
        };
        let (jobs, received) = channel::<Sender<()>>();
        std::thread::spawn(move || {
            for done in received {
                if let Err(error) = worker.convert_all() {
                    eprintln!("No se pudieron revisar los videos: {error}");
                }
                let _ = done.send(());
            }
        });
        Ok(Self { shared, jobs: Mutex::new(jobs) })
    }

    /// Revisa todos los videos y convierte los que haga falta. Lo que devuelve avisa al terminar.
    pub fn convert_videos(&self) -> Receiver<()> {
        let (done, finished) = channel();
        let _ = self.jobs.lock().unwrap().send(done);
        finished
    }

    pub fn converting(&self) -> Option<i64> {
        *self.shared.converting.lock().unwrap()
    }

    // Antes de borrar un video: espera a que ffmpeg lo suelte, o Windows no deja borrarlo.
    pub fn cancel(&self, id: i64) {
        let current = self.shared.converting.lock().unwrap();
        if *current != Some(id) {
            return;
        }
        self.shared.cancelled.store(true, Ordering::SeqCst);
        let _ = self
            .shared
            .finished
            .wait_timeout_while(current, Duration::from_secs(5), |converting| *converting == Some(id));
    }

    pub fn stop(&self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        if let Some(id) = self.converting() {
            self.cancel(id);
        }
    }
}

impl<C: VideoConverter> Worker<C> {
    fn convert_all(&self) -> Result<()> {
        let ids: Vec<i64> = self
            .db
            .prepare("SELECT id FROM media WHERE kind = 'video' ORDER BY id")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in ids {
            if self.shared.stopped.load(Ordering::SeqCst) {
                break;
            }
            if let Err(error) = self.convert(id) {
                eprintln!("No se pudo convertir el video {id}: {error}");
            }
        }
        Ok(())
    }

    fn convert(&self, id: i64) -> Result<()> {
        let media = MediaService::new(&self.db, &self.folder);
        let Some(row) = media.row(id)?.filter(|row| row.kind == MediaKind::Video) else {
            return Ok(());
        };
        let file = self.folder.join(format!("{}.{}", row.sha256, row.ext));
        if !self.converter.needs_conversion(&file, &row.ext) {
            return Ok(());
        }
        // Con otro nombre que el original: si el video está al aire, sigue leyendo el archivo de siempre.
        let ext = if row.ext == "mp4" { "m4v" } else { "mp4" };
        let target = self.folder.join(format!("{}.{ext}", row.sha256));
        let temp = self.folder.join(format!("{}.convirtiendo.{ext}", row.sha256));
        {
            let mut converting = self.shared.converting.lock().unwrap();
            self.shared.cancelled.store(false, Ordering::SeqCst);
            *converting = Some(id);
        }
        (self.on_change)();
        let result = (|| {
            self.converter.convert(&file, &temp, &self.shared.cancelled)?;
            // Lo borraron (o importaron otra copia de datos) mientras se convertía.
            if media.row(id)?.is_none_or(|now| now.sha256 != row.sha256) {
                return Ok(());
            }
            fs::rename(&temp, &target)?;
            let size = fs::metadata(&target)?.len() as i64;
            self.db.execute("UPDATE media SET ext = ?1, size = ?2 WHERE id = ?3", params![ext, size, id])?;
            // Si todavía se está reproduciendo, Windows no deja borrarlo: queda en la carpeta, sin usarse.
            let _ = fs::remove_file(&file);
            Ok(())
        })();
        let _ = fs::remove_file(&temp);
        *self.shared.converting.lock().unwrap() = None;
        self.shared.finished.notify_all();
        (self.on_change)();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tempfile::{TempDir, tempdir};

    // Hace de conversor: espera el permiso para terminar, o la cancelación.
    struct Fake {
        calls: Arc<AtomicUsize>,
        go: Mutex<Receiver<()>>,
    }

    impl VideoConverter for Fake {
        fn needs_conversion(&self, _file: &Path, ext: &str) -> bool {
            ext != "m4v"
        }

        fn convert(&self, _file: &Path, output: &Path, cancelled: &AtomicBool) -> Result<()> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            fs::write(output, "convertido")?;
            while self.go.lock().unwrap().recv_timeout(Duration::from_millis(10)).is_err() {
                if cancelled.load(Ordering::SeqCst) {
                    return Err(crate::StoreError::Message("cancelado".into()));
                }
            }
            Ok(())
        }
    }

    struct Setup {
        dir: TempDir,
        db: Connection,
        folder: PathBuf,
        queue: VideoQueue,
        go: Sender<()>,
        calls: Arc<AtomicUsize>,
        changes: Arc<AtomicUsize>,
    }

    fn setup() -> Setup {
        let dir = tempdir().unwrap();
        let file = dir.path().join("prueba.db");
        let db = open_database(&file).unwrap();
        let folder = dir.path().join("media");
        let (go, wait) = channel();
        let calls = Arc::new(AtomicUsize::new(0));
        let changes = Arc::new(AtomicUsize::new(0));
        let counter = changes.clone();
        let queue = VideoQueue::start(&file, &folder, Fake { calls: calls.clone(), go: Mutex::new(wait) }, move || {
            counter.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        fs::write(dir.path().join("celular.mp4"), "hevc 4k").unwrap();
        Setup { dir, db, folder, queue, go, calls, changes }
    }

    impl Setup {
        fn media(&self) -> MediaService<'_> {
            let mut media = MediaService::new(&self.db, &self.folder);
            media.converting = self.queue.converting();
            media
        }
        fn add(&self) -> Receiver<()> {
            self.media().add(&[self.dir.path().join("celular.mp4")]).unwrap();
            self.queue.convert_videos()
        }
        fn files(&self) -> Vec<String> {
            fs::read_dir(&self.folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
        }
        fn wait_start(&self, calls: usize) {
            while self.calls.load(Ordering::SeqCst) < calls {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    #[test]
    fn convierte_en_segundo_plano_y_la_direccion_vieja_sigue_andando() {
        let pc = setup();
        let done = pc.add();
        pc.wait_start(1);
        let before = pc.media().list().unwrap().remove(0);
        assert!(before.converting);
        pc.go.send(()).unwrap();
        done.recv().unwrap();
        let after = pc.media().list().unwrap().remove(0);
        assert!(!after.converting);
        assert!(after.url.ends_with(".m4v"));
        assert_eq!(after.size, "convertido".len() as i64);
        assert_eq!(pc.files().len(), 1);
        assert_eq!(pc.changes.load(Ordering::SeqCst), 2);

        // Un estilo guardado con la dirección de antes encuentra el archivo nuevo.
        let old = pc.media().file_for_name(before.url.rsplit('/').next().unwrap()).unwrap();
        assert_eq!(fs::read_to_string(old).unwrap(), "convertido");
        // Lo ya convertido no se vuelve a tocar.
        pc.queue.convert_videos().recv().unwrap();
        assert_eq!(pc.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn volver_a_agregarlo_no_deja_copias_y_repone_el_archivo_si_falta() {
        let pc = setup();
        let done = pc.add();
        pc.go.send(()).unwrap();
        done.recv().unwrap();
        pc.add().recv().unwrap();
        assert_eq!(pc.files().len(), 1);
        assert!(pc.files()[0].ends_with(".m4v"));

        fs::remove_file(pc.folder.join(&pc.files()[0])).unwrap();
        let done = pc.add();
        pc.wait_start(2);
        assert!(pc.media().list().unwrap()[0].url.ends_with(".mp4"));
        pc.go.send(()).unwrap();
        done.recv().unwrap();
        assert_eq!(pc.files().len(), 1);
        assert!(pc.media().list().unwrap()[0].url.ends_with(".m4v"));
    }

    #[test]
    fn si_lo_borran_mientras_se_convierte_no_queda_nada() {
        let pc = setup();
        let done = pc.add();
        pc.wait_start(1);
        let id = pc.media().list().unwrap()[0].id;
        pc.queue.cancel(id);
        pc.media().remove(id).unwrap();
        done.recv().unwrap();
        assert!(pc.media().list().unwrap().is_empty());
        assert!(pc.files().is_empty());
    }
}
