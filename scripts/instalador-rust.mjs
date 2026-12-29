// Arma el instalador del programa en Rust, con el mismo electron-builder de siempre: así el
// identificador, la carpeta y el latest.yml no cambian y las versiones instaladas se actualizan solas.
//   node scripts/armar-rust.mjs --release && cargo build --release -p ceflyrics-app
//   node scripts/instalador-rust.mjs
import { execFileSync } from 'node:child_process';
import { appendFileSync, cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { build, Platform } from 'electron-builder';

process.chdir(resolve(import.meta.dirname, '..'));
const version = /^version = "(.+)"/m.exec(readFileSync('crates/ceflyrics-app/Cargo.toml', 'utf8'))[1];
const folder = resolve('out-rust/CEFLYRICS');
// El instalador compara la versión del .exe con la suya: con uno viejo adentro nunca coincidirían.
if (!readFileSync('target/release/CEFLYRICS.exe').includes(Buffer.from(`${version}\0`, 'utf16le')))
  throw new Error(`target/release/CEFLYRICS.exe no es la ${version}: falta compilarlo`);

rmSync(folder, { recursive: true, force: true });
mkdirSync(folder, { recursive: true });
cpSync('target/release/CEFLYRICS.exe', join(folder, 'CEFLYRICS.exe'));
cpSync('out-rust/recursos', join(folder, 'resources'), { recursive: true });
const files = {
  LICENSE: 'LICENSE',
  'TERMINOS-Y-CONDICIONES.txt': 'assets/terminos-y-condiciones.txt',
  'licencias/ffmpeg.txt': 'node_modules/ffmpeg-static/ffmpeg.exe.LICENSE',
};
for (const font of ['inter', 'montserrat', 'oswald', 'lora', 'playfair-display', 'merriweather']) {
  files[`licencias/fuente-${font}.txt`] = `node_modules/@fontsource/${font}/LICENSE`;
}
for (const font of ['red-hat-text', 'red-hat-display']) {
  files[`licencias/fuente-${font}.txt`] = `node_modules/@fontsource-variable/${font}/LICENSE`;
}
for (const [name, source] of Object.entries(files)) cpSync(source, join(folder, name));

// Casi todas las licencias de las bibliotecas de Rust piden entregar su texto con el programa.
function cargo(...args) {
  return execFileSync('cargo', args, { encoding: 'utf8', maxBuffer: 1 << 28 });
}
const used = new Set();
for (const [name, target] of [
  ['ceflyrics-app', 'x86_64-pc-windows-msvc'],
  ['ceflyrics-ui', 'wasm32-unknown-unknown'],
]) {
  const tree = cargo('tree', '-p', name, '--target', target, '-e', 'normal', '--prefix', 'none');
  for (const [, crate, crateVersion] of tree.matchAll(/^(\S+) v(\S+)/gm)) used.add(`${crate} ${crateVersion}`);
}
const notices = JSON.parse(cargo('metadata', '--format-version', '1'))
  .packages.filter((item) => item.source && used.has(`${item.name} ${item.version}`))
  .map((item) => {
    const home = dirname(item.manifest_path);
    const texts = readdirSync(home).filter((file) => /^(licen[sc]e|copying|unlicense|notice)/i.test(file));
    const heading = `${item.name} ${item.version}\nLicencia: ${item.license}\n${item.repository ?? ''}\n`;
    return [heading, ...texts.map((file) => readFileSync(join(home, file), 'utf8'))].join('\n');
  });
writeFileSync(join(folder, 'licencias/bibliotecas-rust.txt'), notices.join(`\n${'='.repeat(80)}\n\n`));

await build({
  targets: Platform.WINDOWS.createTarget('nsis'),
  prepackaged: folder,
  publish: 'never',
  config: {
    extends: './electron-builder.yml',
    extraMetadata: { version },
    directories: { output: 'out-rust/instalador' },
  },
});

// El programa instalado muestra estas novedades al ofrecer la versión. Un texto JSON también es YAML válido.
const notes = execFileSync(process.execPath, ['scripts/release-notes.mjs', version], { encoding: 'utf8' });
appendFileSync('out-rust/instalador/latest.yml', `releaseNotes: ${JSON.stringify(notes.trim())}\n`);
