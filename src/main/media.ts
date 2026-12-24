import { createHash } from 'node:crypto';
import { createReadStream, existsSync } from 'node:fs';
import { access, copyFile, mkdir, readdir, rename, rm, stat, writeFile } from 'node:fs/promises';
import { basename, extname, join } from 'node:path';
import { Readable } from 'node:stream';
import type { MediaAddResult, MediaItem } from '@shared/api';
import type { Db } from './db/database';

const KINDS: Record<string, 'image' | 'video'> = {
  jpg: 'image',
  jpeg: 'image',
  png: 'image',
  webp: 'image',
  gif: 'image',
  mp4: 'video',
  m4v: 'video',
  webm: 'video',
  mov: 'video',
};

const MIME: Record<string, string> = {
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  png: 'image/png',
  webp: 'image/webp',
  gif: 'image/gif',
  mp4: 'video/mp4',
  m4v: 'video/mp4',
  webm: 'video/webm',
  mov: 'video/quicktime',
};

export const MEDIA_EXTENSIONS = Object.keys(KINDS);
export const MEDIA_SCHEME = 'cef-media';

type MediaRow = {
  id: number;
  sha256: string;
  kind: 'image' | 'video';
  ext: string;
  original_name: string;
  size: number;
};

export function hashFile(file: string) {
  return new Promise<string>((resolve, reject) => {
    const hash = createHash('sha256');
    createReadStream(file)
      .on('data', (chunk) => hash.update(chunk))
      .on('error', reject)
      .on('end', () => resolve(hash.digest('hex')));
  });
}

// Hace la miniatura de un archivo. Devuelve un JPEG, o null si no se pudo.
export type MakeThumbnail = (file: string, kind: 'image' | 'video') => Promise<Buffer | null>;

// Pasa un video a un formato que reproduzca cualquier tele. Sin esto los videos quedan como vienen.
export type VideoConverter = {
  needsConversion: (file: string, ext: string) => Promise<boolean>;
  convert: (file: string, output: string, signal: AbortSignal) => Promise<void>;
};

// Los archivos se guardan por el hash de su contenido: importar dos veces no ocupa más lugar.
export class MediaService {
  constructor(
    private db: Db,
    private folder: string,
    private makeThumbnail: MakeThumbnail = async () => null,
    private converter?: VideoConverter,
    private onChange: () => void = () => {},
  ) {}

  private converting: { id: number; abort: AbortController } | null = null;
  // El video que se está revisando o convirtiendo: hasta que termine, ffmpeg lo tiene abierto.
  private current: { id: number; done: Promise<void> } | null = null;
  private queue = Promise.resolve();

  async list(): Promise<MediaItem[]> {
    const rows = this.db.prepare('SELECT * FROM media ORDER BY id DESC').all() as MediaRow[];
    return Promise.all(rows.map((row) => this.toItem(row)));
  }

  private async toItem({ id, sha256, kind, ext, original_name, size }: MediaRow): Promise<MediaItem> {
    const url = `${MEDIA_SCHEME}://media/${sha256}.${ext}`;
    const hasThumb = await this.ensureThumbnail(sha256, ext, kind);
    return {
      id,
      kind,
      name: original_name,
      size,
      url,
      ...(this.converting?.id === id ? { converting: true } : {}),
      ...(hasThumb ? { thumb: `${MEDIA_SCHEME}://media/${sha256}.thumb.jpg` } : {}),
    };
  }

  // Las miniaturas se hacen una vez y quedan en disco, también para lo importado antes.
  private async ensureThumbnail(sha256: string, ext: string, kind: 'image' | 'video') {
    const thumb = join(this.folder, `${sha256}.thumb.jpg`);
    try {
      await access(thumb);
      return true;
    } catch {
      const data = await this.makeThumbnail(join(this.folder, `${sha256}.${ext}`), kind).catch(() => null);
      if (!data) return false;
      await writeFile(thumb, data);
      return true;
    }
  }

  async add(files: string[]): Promise<MediaAddResult> {
    await mkdir(this.folder, { recursive: true });
    const result: MediaAddResult = { added: 0, rejected: [] };
    const copied: number[] = [];
    for (const file of files) {
      const ext = extname(file).slice(1).toLowerCase();
      const kind = KINDS[ext];
      // Un archivo vacío no se puede mostrar ni transmitir.
      const size = kind ? (await stat(file)).size : 0;
      if (!size) {
        result.rejected.push(basename(file));
        continue;
      }
      const sha256 = await hashFile(file);
      const known = this.db.prepare('SELECT ext FROM media WHERE sha256 = ?').get(sha256) as
        { ext: string } | undefined;
      // Si ya está, quizás convertido y con otra extensión, copiarlo dejaría un archivo suelto.
      if (known && existsSync(join(this.folder, `${sha256}.${known.ext}`))) continue;
      await copyFile(file, join(this.folder, `${sha256}.${ext}`));
      // Si estaba anotado pero se perdió su archivo, pasa a apuntar al que se acaba de copiar.
      const id = this.db
        .prepare(
          `INSERT INTO media (sha256, kind, ext, original_name, size) VALUES (?, ?, ?, ?, ?)
           ON CONFLICT (sha256) DO UPDATE SET ext = excluded.ext, size = excluded.size
           RETURNING id`,
        )
        .pluck()
        .get(sha256, kind, ext, basename(file), size) as number;
      copied.push(id);
      if (!known) result.added += 1;
    }
    this.convertVideos(copied);
    return result;
  }

  // De a un video por vez y en segundo plano: la consola sigue usable mientras tanto.
  // Sin lista revisa todos: al arrancar y después de importar una copia de datos.
  convertVideos(ids?: number[]) {
    if (!this.converter) return this.queue;
    const all = this.db.prepare("SELECT id FROM media WHERE kind = 'video' ORDER BY id").pluck();
    for (const id of ids ?? (all.all() as number[])) {
      this.queue = this.queue
        .then(() => {
          const done = this.convert(id);
          this.current = { id, done };
          return done;
        })
        .catch((error) => console.error('No se pudo convertir el video', id, error));
    }
    return this.queue;
  }

  // Restos de una conversión que se cortó al cerrar el programa.
  // Solo al arrancar: va primero en la cola, antes de que se escriba ninguno nuevo.
  removeLeftovers() {
    this.queue = this.queue
      .then(async () => {
        const names = await readdir(this.folder);
        for (const name of names.filter((n) => n.includes('.convirtiendo.'))) {
          await rm(join(this.folder, name), { force: true });
        }
      })
      // Sin carpeta todavía no hay nada que limpiar.
      .catch(() => {});
    return this.queue;
  }

  stop() {
    this.converting?.abort.abort();
  }

  private async convert(id: number) {
    const find = () => this.db.prepare('SELECT * FROM media WHERE id = ?').get(id) as MediaRow | undefined;
    const row = find();
    if (!row || row.kind !== 'video' || !this.converter) return;
    const file = join(this.folder, `${row.sha256}.${row.ext}`);
    // El segundo control es por si lo borraron mientras se lo revisaba.
    if (!(await this.converter.needsConversion(file, row.ext)) || !find()) return;
    // Con otro nombre que el original: si el video está al aire, sigue leyendo el archivo de siempre.
    const ext = row.ext === 'mp4' ? 'm4v' : 'mp4';
    const target = join(this.folder, `${row.sha256}.${ext}`);
    const temp = join(this.folder, `${row.sha256}.convirtiendo.${ext}`);
    this.converting = { id, abort: new AbortController() };
    this.onChange();
    try {
      await this.converter.convert(file, temp, this.converting.abort.signal);
      // Lo borraron (o importaron otra copia de datos) mientras se convertía.
      if (find()?.sha256 !== row.sha256) return;
      await rename(temp, target);
      const { size } = await stat(target);
      this.db.prepare('UPDATE media SET ext = ?, size = ? WHERE id = ?').run(ext, size, id);
      // Si todavía se está reproduciendo, Windows no deja borrarlo: queda en la carpeta, sin usarse.
      await rm(file, { force: true }).catch(() => {});
    } finally {
      this.converting = null;
      await rm(temp, { force: true }).catch(() => {});
      this.onChange();
    }
  }

  async remove(id: number) {
    const row = this.db.prepare('SELECT * FROM media WHERE id = ?').get(id) as MediaRow | undefined;
    if (!row) return;
    if (this.converting?.id === id) this.stop();
    this.db.prepare('DELETE FROM media WHERE id = ?').run(id);
    // Windows no deja borrar lo que ffmpeg todavía está leyendo.
    if (this.current?.id === id) await this.current.done.catch(() => {});
    await rm(join(this.folder, `${row.sha256}.${row.ext}`), { force: true });
    await rm(join(this.folder, `${row.sha256}.thumb.jpg`), { force: true });
  }

  // Respuesta del protocolo cef-media, con Range para que el video pueda saltar.
  async serve(request: Request) {
    const name = new URL(request.url).pathname.slice(1);
    const match = /^([0-9a-f]{64})(\.thumb)?\.([a-z0-9]+)$/.exec(name);
    if (!match) return new Response(null, { status: 404 });
    let ext = match[3];
    let file = join(this.folder, name);
    let size: number;
    try {
      ({ size } = await stat(file));
    } catch {
      // Un estilo o la pantalla pueden tener guardado el nombre de antes de convertir el video.
      const row = match[2]
        ? undefined
        : (this.db.prepare('SELECT ext FROM media WHERE sha256 = ?').get(match[1]) as { ext: string } | undefined);
      if (!row || row.ext === ext) return new Response(null, { status: 404 });
      ext = row.ext;
      file = join(this.folder, `${match[1]}.${ext}`);
      try {
        ({ size } = await stat(file));
      } catch {
        return new Response(null, { status: 404 });
      }
    }
    // Una copia vieja puede tener un archivo vacío: no hay rango que leer.
    if (!size) return new Response(null, { status: 404 });
    const headers = new Headers({
      'Content-Type': MIME[ext] ?? 'application/octet-stream',
      'Accept-Ranges': 'bytes',
    });
    const range = /^bytes=(\d*)-(\d*)$/.exec(request.headers.get('range') ?? '');
    let start = 0;
    let end = size - 1;
    if (range && (range[1] || range[2])) {
      if (range[1]) {
        start = Number(range[1]);
        if (range[2]) end = Math.min(Number(range[2]), end);
      } else {
        start = Math.max(0, size - Number(range[2]));
      }
      if (start > end) return new Response(null, { status: 416 });
      headers.set('Content-Range', `bytes ${start}-${end}/${size}`);
    }
    headers.set('Content-Length', String(end - start + 1));
    const body = Readable.toWeb(createReadStream(file, { start, end })) as ReadableStream;
    return new Response(body, { status: range && (range[1] || range[2]) ? 206 : 200, headers });
  }
}
