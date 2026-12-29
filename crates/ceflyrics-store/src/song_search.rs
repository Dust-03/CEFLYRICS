//! Busca en los discos archivos de canciones que se puedan importar. No carga nada: arma la lista para elegir.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::fs::{self, DirEntry, File};
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ceflyrics_core::api::{FoundSongs, SongFileKind};
use ceflyrics_core::reference::fold;

use crate::Result;
use crate::song_import::{MAX_JSON, SongImporter, decode_text};

// Del sistema y de los programas: ahí no hay canciones, y son la mayor parte del disco.
const SKIPPED: [&str; 12] = [
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "appdata",
    "system volume information",
    "recovery",
    "perflogs",
    "msocache",
    "node_modules",
    "steamapps",
    "windowsapps",
];
// Un TXT no dice qué es: solo cuenta en una carpeta con uno de estos nombres.
const SONG_FOLDERS: [&str; 10] =
    ["cancion", "letra", "himno", "coro", "alabanza", "adoracion", "holyrics", "lyric", "song", "hymn"];
const MAX_TEXT: u64 = 64 * 1024;
const PEEK: u64 = 64 * 1024;
// shortcut: más abajo de esto no mira, porque en una PC con muchos programas no alcanzaría el tiempo. Subirlo si
// alguien guarda canciones más adentro.
const MAX_DEPTH: usize = 5;
// Las canciones OpenLyrics van juntas: si los primeros XML de una carpeta son de otra cosa, los demás también.
const FOREIGN_XML: usize = 3;
// OneDrive y parecidos: leer un archivo que está solo en la nube lo descargaría.
const ONLY_IN_CLOUD: u32 = 0x1000 | 0x4_0000 | 0x40_0000;

fn is_skipped(name: &str) -> bool {
    name.starts_with(['.', '$']) || SKIPPED.contains(&name.to_lowercase().as_str())
}

/// Lo de adentro es de un programa (Holyrics\Holyrics.exe) o es código, no canciones sueltas.
fn is_foreign(folder: &Path, entries: &[DirEntry]) -> bool {
    let own_exe = folder.file_name().map(|name| format!("{}.exe", name.to_string_lossy()));
    entries.iter().any(|entry| {
        let name = entry.file_name();
        name == ".git" || own_exe.as_ref().is_some_and(|exe| name.eq_ignore_ascii_case(exe))
    })
}

/// Cuenta el nombre de la carpeta o el de la que la contiene: Letras\A-M.
fn is_song_folder(folder: &Path) -> bool {
    folder.iter().rev().take(2).any(|part| {
        let name = fold(&part.to_string_lossy());
        SONG_FOLDERS.iter().any(|word| name.contains(word))
    })
}

fn starts_like(file: &Path, matches: impl Fn(&str) -> bool) -> bool {
    let mut start = Vec::new();
    let read = File::open(file).and_then(|file| file.take(PEEK).read_to_end(&mut start));
    read.is_ok() && matches(&decode_text(&start))
}

fn kind_of(entry: &DirEntry, in_song_folder: bool) -> Option<SongFileKind> {
    let (path, data) = (entry.path(), entry.metadata().ok()?);
    if data.file_attributes() & ONLY_IN_CLOUD != 0 || data.len() == 0 {
        return None;
    }
    match path.extension()?.to_str()?.to_lowercase().as_str() {
        "json" if data.len() <= MAX_JSON => {
            let is_export = |text: &str| {
                text.contains("\"lyrics\"") && (text.contains("\"paragraphs\"") || text.contains("\"full_text\""))
            };
            starts_like(&path, is_export).then_some(SongFileKind::Holyrics)
        }
        "xml" if data.len() <= MAX_TEXT * 4 => {
            starts_like(&path, |text| text.contains("openlyrics.info")).then_some(SongFileKind::OpenLyrics)
        }
        "txt" if in_song_folder && data.len() <= MAX_TEXT => Some(SongFileKind::Text),
        _ => None,
    }
}

/// Recorre las carpetas de a un nivel por vez: si se acaba el tiempo, lo más a mano ya se miró. Devuelve lo que
/// encontró, por carpeta y tipo, y si llegó a mirar todo.
pub fn search_songs(
    importer: &SongImporter<'_>,
    roots: Vec<PathBuf>,
    deadline: Instant,
    mut on_progress: impl FnMut(usize),
) -> Result<(Vec<FoundSongs>, bool)> {
    let mut seen = HashSet::new();
    let mut pending: VecDeque<_> = roots.into_iter().map(|root| (root, 0)).collect();
    let mut groups = BTreeMap::<(PathBuf, SongFileKind), Vec<PathBuf>>::new();
    let mut complete = true;
    while let Some((folder, depth)) = pending.pop_front() {
        if Instant::now() > deadline {
            complete = false;
            break;
        }
        // Documentos, por ejemplo, también está adentro del disco.
        if !seen.insert(folder.to_string_lossy().to_lowercase()) {
            continue;
        }
        on_progress(seen.len());
        // Una carpeta sin permiso no corta la búsqueda.
        let entries: Vec<_> = fs::read_dir(&folder).into_iter().flatten().flatten().collect();
        if is_foreign(&folder, &entries) {
            continue;
        }
        let in_song_folder = is_song_folder(&folder);
        let mut foreign_xml = 0;
        for entry in entries {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if depth < MAX_DEPTH && !is_skipped(&entry.file_name().to_string_lossy()) {
                    pending.push_back((entry.path(), depth + 1));
                }
                continue;
            }
            let is_xml = entry.path().extension().is_some_and(|kind| kind.eq_ignore_ascii_case("xml"));
            if !kind.is_file() || (is_xml && foreign_xml == FOREIGN_XML) {
                continue;
            }
            match kind_of(&entry, in_song_folder) {
                Some(kind) => groups.entry((folder.clone(), kind)).or_default().push(entry.path()),
                None if is_xml => foreign_xml += 1,
                None => {}
            }
        }
    }
    let mut found = Vec::new();
    for ((folder, kind), files) in groups {
        let result = importer.check(&files)?;
        let repeated = result.repeated.unwrap_or(0);
        if result.added + repeated > 0 {
            let files = files.iter().map(|file| file.to_string_lossy().into_owned()).collect();
            found.push(FoundSongs {
                folder: folder.to_string_lossy().into_owned(),
                kind,
                files,
                new: result.added,
                repeated,
            });
        }
    }
    Ok((found, complete))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::songs::{SongInput, SongService};

    #[test]
    fn encuentra_canciones_y_no_confunde_otros_archivos() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, content: &str| {
            let file = dir.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, content).unwrap();
        };
        let song = |title: &str, text: &str| {
            format!(r#"{{"title":"{title}","lyrics":{{"paragraphs":[{{"text":"{text}"}}]}}}}"#)
        };
        write("Descargas/todo.json", &format!("[{},{}]", song("Una", "Letra una"), song("Otra", "Letra otra")));
        write("Descargas/package.json", r#"{"name":"algo","lyrics":"no"}"#);
        write("Descargas/notas.txt", "La lista del súper");
        write("Letras del coro/Tercera.txt", "Letra tercera");
        write(
            "abiertas/a.xml",
            r#"<song xmlns="http://openlyrics.info/namespace/2009/song"><properties><titles><title>Cuarta</title></titles></properties><lyrics><verse name="v1"><lines>Letra cuarta</lines></verse></lyrics></song>"#,
        );
        write("abiertas/otro.xml", "<song><title>No es</title></song>");
        write("Holyrics/Holyrics.exe", "");
        write("Holyrics/logs/registro.txt", "Es del programa");
        write("Holyrics/adentro.json", &song("De adentro", "No se mira"));
        write("codigo/.git/HEAD", "");
        write("codigo/muestra.json", &song("De prueba", "No se mira"));
        write("a/b/c/d/e/f/hondo.json", &song("Honda", "No se mira"));
        write("AppData/todo.json", &song("Escondida", "No se mira"));
        write("node_modules/letras/x.txt", "No se mira");

        let db = crate::database::open_in_memory().unwrap();
        let songs = SongService::new(&db);
        songs.save(&SongInput { id: None, title: "Una".into(), author: String::new(), text: "x".into() }).unwrap();
        let importer = SongImporter::new(&songs);
        let roots = vec![dir.path().join("Descargas"), dir.path().to_path_buf()];
        let soon = Instant::now() + Duration::from_secs(30);
        let (found, complete) = search_songs(&importer, roots.clone(), soon, |_| {}).unwrap();
        assert!(complete);
        let mut kinds: Vec<_> =
            found.iter().map(|item| (item.kind, item.new, item.repeated, item.files.len())).collect();
        kinds.sort();
        assert_eq!(
            kinds,
            [(SongFileKind::Holyrics, 1, 1, 1), (SongFileKind::OpenLyrics, 1, 0, 1), (SongFileKind::Text, 1, 0, 1)]
        );
        // Buscar no carga nada.
        assert_eq!(songs.all().unwrap().len(), 1);

        let (found, complete) =
            search_songs(&importer, roots, Instant::now() - Duration::from_secs(1), |_| {}).unwrap();
        assert!(found.is_empty() && !complete);
    }
}
