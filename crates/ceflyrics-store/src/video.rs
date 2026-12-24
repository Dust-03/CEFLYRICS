//! Lo que se le pide a ffmpeg: mirar un video, pasarlo a un formato que abra cualquier tele y hacer
//! miniaturas. Port de `src/main/video.ts`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ceflyrics_core::state::MediaKind;
use regex::Regex;

use crate::conversion::VideoConverter;
use crate::{Result, StoreError};

// Lo que reproduce cualquier tele: H.264 de 8 bits, hasta 1080p y 30 cuadros, en MP4.
// Los celulares graban en HEVC 4K a 60 cuadros, que el navegador de muchas teles no abre.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoInfo {
    pub codec: String,
    pub pixel_format: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

// Sin ffprobe: alcanza con lo que ffmpeg escribe al abrir el archivo.
pub fn parse_video_info(stderr: &str) -> Option<VideoInfo> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Stream #\S+.*?: Video: (.*)").unwrap());
    static SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d{2,5})x(\d{2,5})\b").unwrap());
    static CODEC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\w+)").unwrap());
    static PIXELS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r",\s*(yuv\w+|nv\w+|p0\w+|gray\w*|rgb\w*|bgr\w*)").unwrap());
    static FPS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([\d.]+) fps").unwrap());
    let line = LINE.captures(stderr)?.get(1)?.as_str();
    let first = |re: &Regex| re.captures(line).map(|found| found[1].to_string()).unwrap_or_default();
    let size = SIZE.captures(line);
    let side = |index: usize| size.as_ref().and_then(|found| found[index].parse().ok()).unwrap_or(0);
    Some(VideoInfo {
        codec: first(&CODEC),
        pixel_format: first(&PIXELS),
        width: side(1),
        height: side(2),
        fps: first(&FPS).parse().unwrap_or(0.0),
    })
}

pub fn is_tv_ready(info: &VideoInfo, ext: &str) -> bool {
    matches!(ext, "mp4" | "m4v")
        && info.codec == "h264"
        && matches!(info.pixel_format.as_str(), "yuv420p" | "yuvj420p")
        && info.width.min(info.height) <= 1080
        && info.fps <= 30.5
}

// El lado corto queda en 1080 como máximo, sea horizontal o vertical (ffmpeg ya lo gira solo).
// Los dos lados quedan pares: H.264 no acepta otra cosa.
const SCALE: &str = "scale=w='if(gte(iw,ih),-2,trunc(min(iw,1080)/2)*2)':h='if(gte(iw,ih),trunc(min(ih,1080)/2)*2,-2)'";

pub struct Ffmpeg {
    pub program: PathBuf,
}

impl Ffmpeg {
    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.arg("-hide_banner").stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command
    }

    pub fn probe(&self, file: &Path) -> Result<Option<VideoInfo>> {
        let output = self.command().arg("-i").arg(file).output()?;
        Ok(parse_video_info(&String::from_utf8_lossy(&output.stderr)))
    }

    pub fn convert_for_tv(&self, input: &Path, output: &Path, cancelled: &AtomicBool) -> Result<()> {
        let mut child = self
            .command()
            .args(["-y", "-loglevel", "error", "-i"])
            .arg(input)
            .args(["-map", "0:v:0", "-map", "0:a:0?", "-vf", SCALE, "-fpsmax", "30"])
            .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "21"])
            .args(["-profile:v", "high", "-level", "4.1", "-pix_fmt", "yuv420p"])
            // El índice al principio: la tele empieza a reproducir sin bajar todo el archivo.
            .args(["-movflags", "+faststart", "-c:a", "aac", "-b:a", "160k", "-ac", "2", "-f", "mp4"])
            .arg(output)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        // Se lee aparte: si la tubería se llena, ffmpeg se queda esperando para siempre.
        let mut pipe = child.stderr.take().expect("stderr va por tubería");
        let errors = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).into_owned()
        });
        let status = loop {
            if cancelled.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(StoreError::Message("Conversión cancelada".into()));
            }
            if let Some(status) = child.try_wait()? {
                break status;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        if status.success() {
            return Ok(());
        }
        let text = errors.join().unwrap_or_default();
        let last = text.trim().lines().last().unwrap_or("").to_string();
        Err(StoreError::Message(if last.is_empty() { format!("ffmpeg terminó con {status}") } else { last }))
    }

    // Un JPEG de 480 de ancho. Los videos suelen empezar en negro: se saca del primer segundo, o del
    // comienzo si dura menos.
    pub fn thumbnail(&self, file: &Path, kind: MediaKind) -> Option<Vec<u8>> {
        let starts: &[&str] = if kind == MediaKind::Video { &["1", "0"] } else { &["0"] };
        starts.iter().find_map(|start| {
            let output = self
                .command()
                .args(["-loglevel", "error", "-ss", start, "-i"])
                .arg(file)
                .args(["-frames:v", "1", "-vf", "scale=480:-2", "-pix_fmt", "yuvj420p", "-q:v", "4"])
                .args(["-c:v", "mjpeg", "-f", "image2pipe", "-"])
                .output()
                .ok()?;
            (output.status.success() && !output.stdout.is_empty()).then_some(output.stdout)
        })
    }
}

impl VideoConverter for Ffmpeg {
    fn needs_conversion(&self, file: &Path, ext: &str) -> bool {
        matches!(self.probe(file), Ok(Some(info)) if !is_tv_ready(&info, ext))
    }

    fn convert(&self, file: &Path, output: &Path, cancelled: &AtomicBool) -> Result<()> {
        self.convert_for_tv(file, output, cancelled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_el_formato_de_lo_que_escribe_ffmpeg() {
        let phone = parse_video_info("  Stream #0:0[0x1](und): Video: hevc (Main 10) (hvc1 / 0x31637668), yuv420p10le(tv, bt2020nc/bt2020/arib-std-b67), 3840x2160, 52000 kb/s, 59.94 fps, 60 tbr, 600 tbn (default)").unwrap();
        assert_eq!(
            phone,
            VideoInfo {
                codec: "hevc".into(),
                pixel_format: "yuv420p10le".into(),
                width: 3840,
                height: 2160,
                fps: 59.94
            }
        );
        assert!(!is_tv_ready(&phone, "mov"));
        let ready = parse_video_info("  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(progressive), 1080x1920 [SAR 1:1 DAR 9:16], 9000 kb/s, 30 fps, 30 tbr, 15360 tbn (default)").unwrap();
        assert!(is_tv_ready(&ready, "mp4"));
        assert!(!is_tv_ready(&ready, "webm"));
        assert!(!is_tv_ready(&VideoInfo { fps: 60.0, ..ready.clone() }, "mp4"));
        assert!(!is_tv_ready(&VideoInfo { width: 2160, height: 3840, ..ready }, "mp4"));
        assert_eq!(parse_video_info("Input #0, png_pipe"), None);
    }

    // Como la de abajo, necesita CEF_FFMPEG.
    #[test]
    fn convierte_un_video_de_tamano_impar() {
        let Some(program) = std::env::var_os("CEF_FFMPEG").map(PathBuf::from) else {
            eprintln!("salteada: falta CEF_FFMPEG");
            return;
        };
        let ffmpeg = Ffmpeg { program };
        let dir = tempfile::tempdir().unwrap();
        // En MKV con FFV1: H.264 no deja ni crear uno impar.
        let input = dir.path().join("impar.mkv");
        let made = ffmpeg
            .command()
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=640x359:rate=30:duration=1"])
            .args(["-c:v", "ffv1", "-pix_fmt", "yuv420p"])
            .arg(&input)
            .status()
            .unwrap();
        assert!(made.success());
        assert_eq!(ffmpeg.probe(&input).unwrap().unwrap().height, 359);
        let output = dir.path().join("tele.mp4");
        ffmpeg.convert_for_tv(&input, &output, &AtomicBool::new(false)).unwrap();
        let after = ffmpeg.probe(&output).unwrap().unwrap();
        assert_eq!((after.codec.as_str(), after.height), ("h264", 358));
    }

    // Necesita ffmpeg: CEF_FFMPEG=ruta. Sin él se saltea, avisando.
    #[test]
    fn ffmpeg_pasa_un_video_de_celular_a_uno_que_abre_la_tele() {
        let Some(program) = std::env::var_os("CEF_FFMPEG").map(PathBuf::from) else {
            eprintln!("salteada: falta CEF_FFMPEG");
            return;
        };
        let ffmpeg = Ffmpeg { program };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("celular.mp4");
        let made = ffmpeg
            .command()
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=1280x1440:rate=60:duration=1"])
            .args(["-c:v", "libx265", "-x265-params", "log-level=error", "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1"])
            .arg(&input)
            .status()
            .unwrap();
        assert!(made.success());
        assert!(ffmpeg.needs_conversion(&input, "mp4"));
        let output = dir.path().join("tele.mp4");
        ffmpeg.convert_for_tv(&input, &output, &AtomicBool::new(false)).unwrap();
        let after = ffmpeg.probe(&output).unwrap().unwrap();
        assert_eq!((after.codec.as_str(), after.width, after.height, after.fps), ("h264", 1080, 1216, 30.0));
        assert!(is_tv_ready(&after, "mp4"));
        // Dura un segundo justo: obliga a volver al comienzo si no hay cuadro en el segundo 1.
        assert!(ffmpeg.thumbnail(&output, MediaKind::Video).unwrap().starts_with(&[0xff, 0xd8]));
    }
}
