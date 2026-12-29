import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, test, type ElectronApplication, type Page } from '@playwright/test';
import { electron, RUST_EXE } from './programa';

// Los botones de salida propios, el temporizador desde la barra y el aviso de versión nueva.
test.skip(!RUST_EXE, 'Es del diseño de la versión en Rust');

const PNG = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==',
  'base64',
);

let dir: string;
let app: ElectronApplication;
let operator: Page;
let output: Page;

async function open(env: Record<string, string> = {}) {
  app = await electron.launch({
    args: ['.'],
    env: { ...process.env, ...env, CEF_OUTPUT: 'window', CEF_USER_DATA: dir } as Record<string, string>,
  });
  await app.firstWindow();
  await expect.poll(() => app.windows().length).toBe(2);
  operator = app.windows().find((w) => w.url().includes('operator'))!;
  output = app.windows().find((w) => w.url().includes('output'))!;
  await expect(operator.locator('button[data-book="43"]')).toBeAttached();
}

test.beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'cef-bot-'));
});

test.afterEach(async () => {
  await app.close();
  rmSync(dir, { recursive: true, force: true });
});

const invoke = (method: string, ...args: unknown[]) =>
  operator.evaluate(
    async ([name, list]) =>
      JSON.parse(await (window as any).__TAURI__.core.invoke('call', { method: name, args: list })),
    [method, args] as const,
  );
const mode = () => operator.evaluate(async () => (await (window as any).ceflyrics.getState()).mode);

async function openKeys() {
  await operator.locator('#tab-configuracion').click();
  await operator.locator('#config-teclas').click();
}

test('se agrega un botón con un texto, y su tecla se elige apretándola', async () => {
  await open();
  await openKeys();
  await operator.locator('#teclas-agregar').click();
  await operator.locator('#tecla-nombre-4').fill('Aviso');
  await operator.locator('#tecla-texto-4').fill('Silenciá el celular');
  await operator.locator('#tecla-texto-4').blur();

  const choose = operator.locator('#tecla-tecla-4');
  await choose.click();
  await expect(choose).toHaveText('Apretá una tecla…');
  // Las que ya usa el programa no sirven, y mientras se elige ninguna hace lo suyo.
  await operator.keyboard.press('ArrowLeft');
  await expect(operator.getByRole('alert')).toContainText('Esa tecla ya se usa');
  await operator.keyboard.press('F10');
  await expect(choose).toHaveText('F10');
  expect(await mode()).toBe('live');
  // Era de "Negro": la pierde.
  await expect(operator.locator('#tecla-tecla-2')).toHaveText('Elegir tecla');

  await choose.click();
  await operator.keyboard.press('b');
  await expect(choose).toHaveText('B');
  await expect(operator.locator('#btn-modo-4 kbd')).toHaveText('B');

  // Escribiendo, la letra es una letra.
  await operator.locator('#tab-biblia').click();
  await operator.locator('#biblia-buscar').click();
  await operator.keyboard.press('b');
  await expect(operator.locator('#biblia-buscar')).toHaveValue('b');
  await expect(output.locator('.cef-text.cef-on')).toHaveCount(0);
  await operator.locator('#biblia-buscar').fill('');
  await operator.locator('#biblia-buscar').blur();

  const shown = output.locator('.cef-text.cef-on .cef-body');
  await operator.keyboard.press('b');
  await expect(shown).toHaveText('Silenciá el celular');
  await expect(operator.locator('#btn-modo-4')).toHaveClass(/primary/);
  // La misma tecla lo saca, también desde la salida.
  await output.keyboard.press('b');
  await expect(shown).toHaveCount(0);

  await app.close();
  await open();
  await operator.locator('#btn-modo-4').click();
  // Es otra ventana: `shown` quedó en la que se cerró.
  await expect(output.locator('.cef-text.cef-on .cef-body')).toHaveText('Silenciá el celular');
});

test('un botón muestra una foto de Medios, y los propios se borran con dos toques', async () => {
  await open();
  const photo = join(dir, 'logo.png');
  writeFileSync(photo, PNG);
  await app.evaluate(({ dialog }, file) => {
    dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [file] })) as typeof dialog.showOpenDialog;
  }, photo);
  await operator.locator('#tab-medios').click();
  await operator.locator('#medio-agregar').click();
  await expect(operator.locator('#medios .item')).toHaveCount(1);

  await openKeys();
  await operator.locator('#teclas-agregar').click();
  await operator.locator('#tecla-accion-4').selectOption('media');
  await operator.locator('#tecla-medio-4').selectOption({ label: 'logo.png' });
  await expect(operator.locator('.content.media img')).toBeVisible();
  await expect(operator.locator('#btn-modo-4')).toHaveText('Foto o video');
  await operator.locator('#tab-biblia').click();
  await operator.locator('#btn-modo-4').click();
  await expect(output.locator('.cef-media.cef-on img')).toBeVisible();
  await expect(operator.locator('#btn-modo-4')).toHaveClass(/primary/);
  await operator.locator('#btn-modo-4').click();
  await expect(output.locator('.cef-media.cef-on')).toHaveCount(0);

  await openKeys();
  // Volver a los de fábrica borraría el propio: pregunta.
  await operator.locator('#teclas-fabrica').click();
  await expect(operator.locator('#teclas-fabrica')).toHaveText('¿Seguro? Se borran los tuyos');
  await operator.locator('#tecla-borrar-4').click();
  await expect(operator.locator('#tecla-borrar-4')).toHaveText('¿Seguro?');
  await operator.locator('#tecla-borrar-4').click();
  await expect(operator.locator('#tecla-nombre-4')).toHaveCount(0);
  await expect(operator.locator('#btn-modo-4')).toHaveCount(0);
});

test('el temporizador en marcha se pone en la esquina o a pantalla completa desde la barra', async () => {
  await open();
  const id = Number(await invoke('timers.save', { name: 'Ofrenda', kind: 'duration', seconds: 300 }));
  await invoke('timers.start', id);
  const strip = operator.locator('#en-marcha');
  const shown = output.locator('.cef-timer.cef-on');
  await expect(strip).toContainText('Ofrenda');
  await expect(shown).toHaveCount(0);
  await strip.locator('[data-poner="esquina"]').click();
  await expect(output.locator('.cef-timer.cef-on.cef-timer-corner')).toHaveCount(1);
  await expect(strip.locator('[data-poner="esquina"]')).toHaveAttribute('aria-pressed', 'true');
  await strip.locator('[data-poner="completa"]').click();
  await expect(output.locator('.cef-timer.cef-on:not(.cef-timer-corner)')).toHaveCount(1);
  await strip.locator('[data-sacar]').click();
  await expect(shown).toHaveCount(0);
  await expect(strip.locator('time')).toHaveText(/^0[45]:\d\d$/);
});

test('con el panel ancho, las flechas de la Biblia no pisan "Otro capítulo"', async () => {
  await open();
  await app.browserWindow(operator).then((w) => w.evaluate((window) => window.setContentSize(1500, 800)));
  await operator.locator('#biblia-buscar').fill('1 tes 3');
  await operator.locator('#biblia-buscar').press('Enter');
  await expect(operator.locator('#biblia-versos')).toBeFocused();
  const grip = (await operator.getByRole('separator', { name: 'Ancho del panel' }).boundingBox())!;
  await operator.mouse.move(grip.x + grip.width / 2, grip.y + grip.height / 2);
  await operator.mouse.down();
  await operator.mouse.move(700, grip.y + grip.height / 2, { steps: 4 });
  await operator.mouse.up();
  // Con el panel ancho los libros quedan al lado.
  await expect(operator.locator('#biblia-volver')).toBeHidden();
  const arrow = (await operator.locator('#biblia-anterior').boundingBox())!;
  for (const link of await operator.locator('.picker-head button').all()) {
    const area = (await link.boundingBox())!;
    const isApart = area.x + area.width <= arrow.x || area.y >= arrow.y + arrow.height;
    expect(isApart, (await link.textContent())!).toBe(true);
  }
});

test.describe('versión nueva', () => {
  let server: Server;
  let isBroken = false;
  const installer = Buffer.alloc(3_000_000, 7);

  test.beforeEach(async () => {
    isBroken = false;
    server = createServer((request, response) => {
      if (!request.url!.endsWith('latest.yml')) return response.end(isBroken ? 'otra cosa' : installer);
      const sha512 = createHash('sha512').update(installer).digest('base64');
      const notes = JSON.stringify('- Botones **propios**.\n- Otra novedad.');
      response.end(
        `version: 99.1.0\npath: CEFLYRICS-Instalador-99.1.0.exe\nsha512: ${sha512}\nreleaseNotes: ${notes}\n`,
      );
    });
    await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
    await open({ CEF_UPDATE_URL: `http://127.0.0.1:${(server.address() as AddressInfo).port}` });
  });

  test.afterEach(() => void server.close());

  test('al abrir avisa qué versión hay y qué trae, la descarga y ofrece instalarla', async () => {
    const notice = operator.locator('#actualizacion');
    await expect(notice).toContainText('99.1.0', { timeout: 20_000 });
    await expect(notice.locator('li')).toHaveText(['Botones propios.', 'Otra novedad.']);
    isBroken = true;
    await operator.locator('#actualizacion-descargar').click();
    await expect(notice.getByRole('alert')).toContainText('No se pudo descargar');
    isBroken = false;
    await operator.locator('#actualizacion-descargar').click();
    await expect(operator.locator('#actualizacion-instalar')).toBeVisible();
    await expect(operator.locator('#actualizacion-al-cerrar')).toBeFocused();
    await operator.locator('#actualizacion-al-cerrar').click();
    await expect(notice).toHaveCount(0);
  });

  test('Esc cierra el aviso y no toca lo que está al aire', async () => {
    await operator.locator('#btn-modo-2').click();
    await expect(operator.locator('#actualizacion')).toBeVisible({ timeout: 20_000 });
    await operator.keyboard.press('Escape');
    await expect(operator.locator('#actualizacion')).toHaveCount(0);
    expect(await mode()).toBe('black');
  });
});
