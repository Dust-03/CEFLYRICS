//! Medios guardados por hash de contenido. Port de la parte de datos de `src/main/media.ts`.
//! Las miniaturas se delegan a un proveedor que se inyecta (en Electron era `nativeImage`).

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use ceflyrics_core::state::MediaKind;
use ceflyrics_core::util::js_slice;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

pub use ceflyrics_core::api::{MediaAddResult, MediaItem};
pub use ceflyrics_core::media::{MEDIA_EXTENSIONS, MEDIA_SCHEME, kind_for_extension};

use crate::{Result, StoreError};

const MAX_NAME: usize = 120;

// Hace la miniatura de un archivo. Devuelve un JPEG, o None si no se pudo.
pub type MakeThumbnail = Box<dyn Fn(&Path, MediaKind) -> Option<Vec<u8>> + Send + Sync>;

#[derive(Debug, Clone)]
pub(crate) struct MediaRow {
    pub id: i64,
    pub sha256: String,
    pub kind: MediaKind,
    pub ext: String,
    original_name: String,
    size: i64,
}

pub fn hash_file(file: &Path) -> Result<String> {
    let mut input = fs::File::open(file)?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

// Los archivos se guardan por el hash de su contenido: importar dos veces no ocupa más lugar.
pub struct MediaService<'a> {
    db: &'a Connection,
    folder: PathBuf,
    make_thumbnail: Option<MakeThumbnail>,
    // El video que se está convirtiendo ahora, para mostrarlo en la lista.
    pub converting: Option<i64>,
}

impl<'a> MediaService<'a> {
    pub fn new(db: &'a Connection, folder: impl Into<PathBuf>) -> Self {
        Self { db, folder: folder.into(), make_thumbnail: None, converting: None }
    }

    pub fn with_thumbnail(db: &'a Connection, folder: impl Into<PathBuf>, make_thumbnail: MakeThumbnail) -> Self {
        Self { db, folder: folder.into(), make_thumbnail: Some(make_thumbnail), converting: None }
    }

    fn row_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MediaRow> {
        let kind_text: String = row.get(2)?;
        Ok(MediaRow {
            id: row.get(0)?,
            sha256: row.get(1)?,
            kind: if kind_text == "video" { MediaKind::Video } else { MediaKind::Image },
            ext: row.get(3)?,
            original_name: row.get(4)?,
            size: row.get(5)?,
        })
    }

    pub fn list(&self) -> Result<Vec<MediaItem>> {
        let mut statement =
            self.db.prepare("SELECT id, sha256, kind, ext, original_name, size FROM media ORDER BY id DESC")?;
        let rows: Vec<MediaRow> = statement.query_map([], Self::row_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        rows.iter().map(|row| self.to_item(row)).collect()
    }

    pub fn find(&self, sha256: &str) -> Result<Option<MediaItem>> {
        let sql = "SELECT id, sha256, kind, ext, original_name, size FROM media WHERE sha256 = ?1";
        let row = self.db.query_row(sql, params![sha256], Self::row_from_row).optional()?;
        row.map(|row| self.to_item(&row)).transpose()
    }

    fn to_item(&self, row: &MediaRow) -> Result<MediaItem> {
        let url = format!("{MEDIA_SCHEME}://media/{}.{}", row.sha256, row.ext);
        let has_thumb = self.ensure_thumbnail(row)?;
        Ok(MediaItem {
            id: row.id,
            kind: row.kind,
            name: row.original_name.clone(),
            size: row.size,
            url,
            thumb: if has_thumb { Some(format!("{MEDIA_SCHEME}://media/{}.thumb.jpg", row.sha256)) } else { None },
            converting: self.converting == Some(row.id),
        })
    }

    // Las miniaturas se hacen una vez y quedan en disco, también para lo importado antes.
    fn ensure_thumbnail(&self, row: &MediaRow) -> Result<bool> {
        let thumb = self.folder.join(format!("{}.thumb.jpg", row.sha256));
        if thumb.exists() {
            return Ok(true);
        }
        let Some(make_thumbnail) = &self.make_thumbnail else {
            return Ok(false);
        };
        let source = self.folder.join(format!("{}.{}", row.sha256, row.ext));
        let Some(data) = make_thumbnail(&source, row.kind) else {
            return Ok(false);
        };
        fs::write(&thumb, data)?;
        Ok(true)
    }

    /// Devuelve también los ids de lo que se copió: son los que quizás haya que convertir.
    pub fn add(&self, files: &[PathBuf]) -> Result<(MediaAddResult, Vec<i64>)> {
        fs::create_dir_all(&self.folder)?;
        let mut result = MediaAddResult { added: 0, rejected: Vec::new() };
        let mut copied = Vec::new();
        for file in files {
            let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let ext = file.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default();
            let Some(kind) = kind_for_extension(&ext) else {
                result.rejected.push(name);
                continue;
            };
            let size = fs::metadata(file)?.len() as i64;
            // Un archivo vacío no se puede mostrar ni transmitir.
            if size == 0 {
                result.rejected.push(name);
                continue;
            }
            let sha256 = hash_file(file)?;
            let known: Option<String> = self
                .db
                .query_row("SELECT ext FROM media WHERE sha256 = ?1", params![sha256], |row| row.get(0))
                .optional()?;
            // Si ya está, quizás convertido y con otra extensión, copiarlo dejaría un archivo suelto.
            if known.as_ref().is_some_and(|ext| self.folder.join(format!("{sha256}.{ext}")).exists()) {
                continue;
            }
            fs::copy(file, self.folder.join(format!("{sha256}.{ext}")))?;
            let kind_text = match kind {
                MediaKind::Image => "image",
                MediaKind::Video => "video",
            };
            // Si estaba anotado pero se perdió su archivo, pasa a apuntar al que se acaba de copiar.
            copied.push(self.db.query_row(
                "INSERT INTO media (sha256, kind, ext, original_name, size) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (sha256) DO UPDATE SET ext = excluded.ext, size = excluded.size
                 RETURNING id",
                params![sha256, kind_text, ext, name, size],
                |row| row.get(0),
            )?);
            if known.is_none() {
                result.added += 1;
            }
        }
        Ok((result, copied))
    }

    pub(crate) fn row(&self, id: i64) -> Result<Option<MediaRow>> {
        Ok(self
            .db
            .query_row(
                "SELECT id, sha256, kind, ext, original_name, size FROM media WHERE id = ?1",
                params![id],
                Self::row_from_row,
            )
            .optional()?)
    }

    /// Cambia el nombre con el que se ve. El archivo se guarda por su contenido: no se toca.
    pub fn rename(&self, id: i64, name: &str) -> Result<String> {
        let name = js_slice(&name.split_whitespace().collect::<Vec<_>>().join(" "), MAX_NAME);
        if name.is_empty() {
            return Err(StoreError::Message("Falta el nombre del archivo".into()));
        }
        self.db.execute("UPDATE media SET original_name = ?1 WHERE id = ?2", params![name, id])?;
        Ok(name)
    }

    /// `release` espera a que ffmpeg suelte el video: Windows no deja borrar lo que otro está leyendo.
    pub fn remove(&self, id: i64, release: impl FnOnce()) -> Result<()> {
        let Some(row) = self.row(id)? else {
            return Ok(());
        };
        self.db.execute("DELETE FROM media WHERE id = ?1", params![id])?;
        release();
        for path in [
            self.folder.join(format!("{}.{}", row.sha256, row.ext)),
            self.folder.join(format!("{}.thumb.jpg", row.sha256)),
        ] {
            match fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(StoreError::Io(error)),
            }
        }
        Ok(())
    }

    /// El archivo al que apunta `/media/<nombre>` o el protocolo `cef-media://media/<nombre>`.
    pub fn file_for_name(&self, name: &str) -> Option<PathBuf> {
        let valid = name
            .strip_suffix(".thumb.jpg")
            .map(|stem| stem.len() == 64 && stem.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
            .unwrap_or(false)
            || {
                let (stem, ext) = name.rsplit_once('.')?;
                stem.len() == 64
                    && stem.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                    && !ext.is_empty()
                    && ext.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            };
        if !valid {
            return None;
        }
        let path = self.folder.join(name);
        if path.is_file() {
            return Some(path);
        }
        // Un estilo o la pantalla pueden tener guardado el nombre de antes de convertir el video.
        let sha256 = name.split('.').next()?;
        let ext: String = (!name.ends_with(".thumb.jpg"))
            .then(|| self.db.query_row("SELECT ext FROM media WHERE sha256 = ?1", params![sha256], |row| row.get(0)))?
            .ok()?;
        let path = self.folder.join(format!("{sha256}.{ext}"));
        path.is_file().then_some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::open_in_memory;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tempfile::tempdir;

    #[test]
    fn archivo_importado_dos_veces_ocupa_lugar_una_sola_vez() {
        let dir = tempdir().unwrap();
        let db = open_in_memory().unwrap();
        let folder = dir.path().join("media");
        let media = MediaService::new(&db, &folder);
        fs::write(dir.path().join("foto.png"), "contenido").unwrap();
        fs::write(dir.path().join("copia.png"), "contenido").unwrap();
        fs::write(dir.path().join("virus.exe"), "x").unwrap();
        fs::write(dir.path().join("vacio.png"), "").unwrap();

        let files = ["foto.png", "copia.png", "virus.exe", "vacio.png"].map(|name| dir.path().join(name));
        let (result, copied) = media.add(&files).unwrap();
        assert_eq!(result, MediaAddResult { added: 1, rejected: vec!["virus.exe".into(), "vacio.png".into()] });
        assert_eq!(copied, [media.list().unwrap()[0].id]);
        assert_eq!(media.list().unwrap().len(), 1);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

        let id = media.list().unwrap()[0].id;
        assert_eq!(media.rename(id, "  Fondo \n de Navidad ").unwrap(), "Fondo de Navidad");
        assert!(media.rename(id, " ").is_err());
        // Volver a importarlo no le devuelve el nombre de antes.
        media.add(&files).unwrap();
        assert_eq!(media.list().unwrap()[0].name, "Fondo de Navidad");

        media.remove(id, || {}).unwrap();
        assert!(media.list().unwrap().is_empty());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    }

    #[test]
    fn la_miniatura_se_hace_una_vez_y_se_borra_con_el_archivo() {
        let dir = tempdir().unwrap();
        let db = open_in_memory().unwrap();
        let folder = dir.path().join("media");
        let made = Arc::new(AtomicUsize::new(0));
        let counter = made.clone();
        let media = MediaService::with_thumbnail(
            &db,
            &folder,
            Box::new(move |_path, _kind| {
                counter.fetch_add(1, Ordering::SeqCst);
                Some(b"jpeg".to_vec())
            }),
        );
        fs::write(dir.path().join("foto.png"), "contenido").unwrap();
        media.add(&[dir.path().join("foto.png")]).unwrap();
        let first = media.list().unwrap();
        let _ = media.list().unwrap();
        assert_eq!(made.load(Ordering::SeqCst), 1);
        let item = &first[0];
        assert!(item.thumb.as_ref().unwrap().ends_with(".thumb.jpg"));
        media.remove(item.id, || {}).unwrap();
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    }

    #[test]
    fn sin_miniatura_el_medio_sigue_funcionando() {
        let dir = tempdir().unwrap();
        let db = open_in_memory().unwrap();
        let media = MediaService::with_thumbnail(&db, dir.path().join("media"), Box::new(|_path, _kind| None));
        fs::write(dir.path().join("video.mp4"), "contenido").unwrap();
        media.add(&[dir.path().join("video.mp4")]).unwrap();
        let item = media.list().unwrap();
        assert_eq!(item[0].thumb, None);
        assert_eq!(item[0].kind, MediaKind::Video);
    }
}
