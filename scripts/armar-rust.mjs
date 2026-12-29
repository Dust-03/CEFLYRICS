// Arma lo que necesita el programa en Rust: las pantallas (out-rust/web), que van adentro del
// ejecutable, y lo que va al lado (out-rust/recursos).
//   node scripts/armar-rust.mjs            para probar
//   node scripts/armar-rust.mjs --release  para publicar
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { build } from 'vite';

const release = process.argv.includes('--release');
const root = resolve(import.meta.dirname, '..');
process.chdir(root);
const out = (...parts) => join(root, 'out-rust', ...parts);
const pages = (name) => join(root, 'crates/ceflyrics-ui/paginas', name);
const run = (program, args) => execFileSync(program, args, { stdio: 'inherit' });

await build({ configFile: 'vite.motor.config.ts', logLevel: 'warn' });
await build({ configFile: 'vite.lan.config.ts', logLevel: 'warn', build: { outDir: 'out-rust/recursos/lan' } });

const target = 'wasm32-unknown-unknown';
const profile = release ? 'pantallas' : 'dev';
run('cargo', ['build', '-p', 'ceflyrics-ui', '--target', target, '--profile', profile, '--target-dir', 'target/wasm']);
const compiled = join(root, 'target/wasm', target, release ? 'pantallas' : 'debug');

function screen(name, folder, styles) {
  mkdirSync(folder, { recursive: true });
  run('wasm-bindgen', ['--target', 'web', '--no-typescript', '--out-dir', folder, join(compiled, `${name}.wasm`)]);
  for (const file of readdirSync(out('motor'))) cpSync(out('motor', file), join(folder, file));
  cpSync(pages('arranque.js'), join(folder, 'arranque.js'));
  const css = styles.map((style) => readFileSync(join(root, 'crates/ceflyrics-ui/estilos', `${style}.css`), 'utf8'));
  writeFileSync(join(folder, `${name}.css`), css.join('\n'));
}

rmSync(out('web'), { recursive: true, force: true });
rmSync(out('recursos/control'), { recursive: true, force: true });
const panels = [
  'biblia',
  'canciones',
  'medios',
  'atajos',
  'tiempo',
  'estilos',
  'teclas',
  'datos',
  'lan',
  'barra',
  'marcha',
  'tira',
  'pedido',
  'version',
];
screen('operator', out('web'), ['tema', 'pantalla', 'inicio', ...panels, 'app']);
screen('control', out('recursos/control/assets'), ['tema', 'pantalla', 'inicio', 'remoto', 'marcha', 'vincular']);
cpSync(join(root, 'assets/logo-cef.svg'), out('web/logo-cef.svg'));
for (const name of ['operator.html', 'output.html', 'output.js']) cpSync(pages(name), out('web', name));
cpSync(pages('control.html'), out('recursos/control/index.html'));

// Lo que no se genera acá: las biblias salen de `npm run bibles` y FFmpeg, de ffmpeg-static.
const extras = {
  'bibles.db': 'resources/bibles.db',
  'ceflyrics-control.apk': 'descargas/ceflyrics-control.apk',
  'ffmpeg.exe': 'node_modules/ffmpeg-static/ffmpeg.exe',
};
for (const [name, source] of Object.entries(extras)) {
  if (existsSync(source)) cpSync(source, out('recursos', name));
  else if (release) throw new Error(`Falta ${source}`);
  else console.warn(`Aviso: falta ${source}`);
}

// El programa compilado con --release los busca al lado suyo: sin esto, probaría páginas viejas.
cpSync(out('recursos'), join(root, 'target/release/resources'), { recursive: true });
