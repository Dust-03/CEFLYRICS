import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, test, type ElectronApplication, type Page } from '@playwright/test';
import { electron, RUST_EXE } from './programa';

// Biblia favorita, atajos de un toque, menús propios y búsqueda de canciones en la PC.
test.skip(!RUST_EXE, 'Es de la versión en Rust');

let dir: string;
let app: ElectronApplication;
let operator: Page;
let output: Page;

async function launch() {
  app = await electron.launch({
    args: ['.'],
    env: { ...process.env, CEF_OUTPUT: 'window', CEF_USER_DATA: join(dir, 'datos') },
  });
  await app.firstWindow();
  await expect.poll(() => app.windows().length).toBe(2);
  operator = app.windows().find((w) => w.url().includes('operator'))!;
  output = app.windows().find((w) => w.url().includes('output'))!;
  await expect(operator.locator('button[data-book="43"]')).toBeVisible();
}

test.beforeEach(async () => {
  dir = mkdtempSync(join(tmpdir(), 'cef-hal-'));
  await launch();
});

test.afterEach(async () => {
  await app.close();
  rmSync(dir, { recursive: true, force: true });
});

const version = () => operator.locator('#biblia-version');

async function chooseVerse(text: string) {
  await operator.locator('#biblia-buscar').fill(text);
  await operator.locator('#biblia-buscar').press('Enter');
  await expect(operator.locator('#biblia-versos')).toBeFocused();
}

test('la Biblia favorita es la que aparece al abrir', async () => {
  const usual = await version().inputValue();
  const other = await version()
    .locator('option')
    .evaluateAll((all, usual) => (all as HTMLOptionElement[]).map((o) => o.value).find((v) => v !== usual)!, usual);
  await version().selectOption(other);
  await operator.locator('#biblia-favorita').click();
  await expect(operator.locator('#biblia-favorita')).toHaveAttribute('aria-pressed', 'true');

  await app.close();
  await launch();
  await expect(version()).toHaveValue(other);
  await expect(operator.locator('#biblia-favorita')).toHaveAttribute('aria-pressed', 'true');

  // Otro toque la saca, y vuelve la de siempre.
  await operator.locator('#biblia-favorita').click();
  await expect(operator.locator('#biblia-favorita')).toHaveAttribute('aria-pressed', 'false');
  await app.close();
  await launch();
  await expect(version()).toHaveValue(usual);
});

test('el versículo elegido se guarda en atajos con un botón o con G, y la barra lo muestra', async () => {
  const save = operator.locator('#btn-guardar-atajo');
  await expect(save).toBeDisabled();
  await chooseVerse('sal 23 1');
  await save.click();
  await expect(save).toContainText('En atajos');
  const bar = operator.locator('#barra-atajos');
  await expect(bar).toContainText('Salmos 23:1');
  // Con la barra en otro tipo, lo recién guardado tiene que verse igual.
  const filter = operator.locator('#barra-atajos-filtro');
  await filter.selectOption({ index: 0 });
  await expect(bar).not.toContainText('Salmos 23:1');

  await operator.locator('#btn-siguiente').click();
  await expect(save).toContainText('A atajos');
  await operator.keyboard.press('g');
  await expect(save).toContainText('En atajos');
  await expect(bar).toContainText('Salmos 23:2');
  await operator.keyboard.press('g');
  await expect(save).toContainText('A atajos');
  await expect(bar).not.toContainText('Salmos 23:2');
});

test('con un menú abierto, Esc lo cierra y no saca lo que está al aire', async () => {
  await chooseVerse('sal 23 1');
  await operator.locator('#btn-aire').click();
  await expect(output.locator('.cef-body')).toContainText('pastor');
  const open = () => version().evaluate((select) => select.matches(':open'));
  await version().click();
  await expect.poll(open).toBe(true);
  await operator.keyboard.press('Escape');
  await expect.poll(open).toBe(false);
  await operator.waitForTimeout(200);
  await expect(output.locator('.cef-body')).toContainText('pastor');
  await operator.keyboard.press('Escape');
  await expect(output.locator('.cef-body')).toHaveText('');
});

test('busca canciones en las carpetas, muestra lo nuevo y carga lo elegido', async () => {
  const roots = join(dir, 'disco');
  for (const folder of ['Descargas', 'Letras', 'Trabajo']) mkdirSync(join(roots, folder), { recursive: true });
  const song = (title: string) => ({ title, artist: '', lyrics: { full_text: `Uno de ${title}\n\nDos` } });
  writeFileSync(join(roots, 'Descargas', 'export.json'), JSON.stringify([song('Luz nueva'), song('Ya cargada')]));
  writeFileSync(join(roots, 'Letras', 'Camino de paz.txt'), 'Tres\n\nCuatro');
  writeFileSync(join(roots, 'Trabajo', 'package.json'), '{"name":"nada","version":"1.0.0"}');
  writeFileSync(join(roots, 'Trabajo', 'notas.txt'), 'Comprar pan');
  await operator.evaluate(() => window.ceflyrics.songs.save({ title: 'Ya cargada', author: '', text: 'Uno\n\nDos' }));
  await app.evaluate(({ dialog }, path) => {
    dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [path] })) as typeof dialog.showOpenDialog;
  }, roots);

  await operator.locator('#tab-configuracion').click();
  await operator.locator('#config-datos').click();
  await operator.locator('#canciones-buscar').click();
  const found = operator.locator('#canciones-encontradas li');
  await expect(found).toHaveCount(2);
  const exported = found.filter({ hasText: 'Exportadas de Holyrics' });
  await expect(exported).toContainText('1 canción, y 1 que ya tenés');
  await expect(exported.getByRole('checkbox')).toBeChecked();
  const text = found.filter({ hasText: 'TXT' });
  await expect(text.getByRole('checkbox')).not.toBeChecked();
  // Buscar no carga nada solo.
  expect(await operator.evaluate(async () => (await window.ceflyrics.songs.list('')).length)).toBe(1);

  await expect(operator.locator('#canciones-cargar')).toHaveText('Cargar 1 canción');
  await text.getByRole('checkbox').check();
  await expect(operator.locator('#canciones-cargar')).toHaveText('Cargar 2 canciones');
  await operator.locator('#canciones-cargar').click();
  await expect(operator.locator('#canciones-encontradas')).toHaveCount(0);
  const titles = () =>
    operator.evaluate(async () => (await window.ceflyrics.songs.list('')).map((s) => s.title).sort());
  await expect.poll(titles).toEqual(['Camino de paz', 'Luz nueva', 'Ya cargada']);
});
