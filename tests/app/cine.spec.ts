import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, test, type ElectronApplication, type Page } from '@playwright/test';
import { electron, RUST_EXE } from './programa';

// El diseño de la consola en Rust: partes que se agrandan, se achican y se ocultan.
test.skip(!RUST_EXE, 'Es del diseño de la versión en Rust');

const PNG = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==',
  'base64',
);

let dir: string;
let app: ElectronApplication;
let operator: Page;
let output: Page;

async function open() {
  app = await electron.launch({ args: ['.'], env: { ...process.env, CEF_OUTPUT: 'window', CEF_USER_DATA: dir } });
  await app.firstWindow();
  await expect.poll(() => app.windows().length).toBe(2);
  operator = app.windows().find((w) => w.url().includes('operator'))!;
  output = app.windows().find((w) => w.url().includes('output'))!;
  await expect(operator.locator('button[data-book="43"]')).toBeAttached();
}

test.beforeEach(async () => {
  dir = mkdtempSync(join(tmpdir(), 'cef-cin-'));
  await open();
});

test.afterEach(async () => {
  await app.close();
  rmSync(dir, { recursive: true, force: true });
});

const box = async (selector: string) => (await operator.locator(selector).boundingBox())!;
const grip = (label: string) => operator.getByRole('separator', { name: label });

async function drag(label: string, dx: number, dy: number) {
  const area = (await grip(label).boundingBox())!;
  const [x, y] = [area.x + area.width / 2, area.y + area.height / 2];
  await operator.mouse.move(x, y);
  await operator.mouse.down();
  await operator.mouse.move(x + dx / 2, y + dy / 2, { steps: 3 });
  await operator.mouse.move(x + dx, y + dy, { steps: 3 });
  await operator.mouse.up();
}

async function chooseVerse(text: string) {
  await operator.locator('#biblia-buscar').fill(text);
  await operator.locator('#biblia-buscar').press('Enter');
  await expect(operator.locator('#biblia-versos')).toBeFocused();
}

test('las partes se agrandan arrastrando, y el tamaño queda al cerrar y abrir', async () => {
  const panel = (await box('.drawer')).width;
  await drag('Ancho del panel', 80, 0);
  await expect.poll(async () => (await box('.drawer')).width).toBeCloseTo(panel + 80, -1);

  const side = (await box('aside')).width;
  await drag('Ancho de la vista previa', -60, 0);
  await expect.poll(async () => (await box('aside')).width).toBeCloseTo(side + 60, -1);

  await chooseVerse('sal 23 1');
  const frame = (await box('.frame >> nth=0')).width;
  await drag('Alto de las diapositivas', 0, -36);
  await expect.poll(async () => (await box('.frame >> nth=0')).width).toBeCloseTo(frame + 64, -1);

  await app.close();
  await open();
  await expect.poll(async () => (await box('.drawer')).width).toBeCloseTo(panel + 80, -1);
  await expect.poll(async () => (await box('aside')).width).toBeCloseTo(side + 60, -1);
  await grip('Ancho del panel').dblclick();
  await expect.poll(async () => (await box('.drawer')).width).toBeCloseTo(panel, -1);
});

test('cada parte se oculta y se vuelve a mostrar', async () => {
  await operator.locator('#btn-ocultar-panel').click();
  await expect(operator.locator('.drawer')).toBeHidden();
  // El primer toque en un menú trae el panel como estaba.
  await operator.locator('#tab-biblia').click();
  await expect(operator.locator('button[data-book="43"]')).toBeVisible();

  await drag('Ancho del panel', -500, 0);
  await expect(operator.locator('.drawer')).toBeHidden();
  await grip('Ancho del panel').press('ArrowRight');
  await expect(operator.locator('.drawer')).toBeVisible();

  await drag('Ancho de la vista previa', 200, 0);
  await expect(operator.locator('aside')).toBeHidden();
  await drag('Ancho de la vista previa', -210, 0);
  await expect(operator.locator('aside')).toBeVisible();

  await operator.locator('#btn-ocultar-barra').click();
  await expect(operator.locator('#biblia-buscar')).toBeHidden();
  await expect(operator.locator('#ventana-close')).toBeVisible();
  await operator.locator('#btn-mostrar-barra').click();
  await expect(operator.locator('#biblia-buscar')).toBeVisible();

  await operator.locator('#btn-ocultar-menu').click();
  await expect(operator.locator('#tab-biblia')).toBeHidden();
  await operator.locator('#btn-mostrar-menu').click();
  await expect(operator.locator('#tab-biblia')).toBeVisible();
});

test('Solo pantalla oculta todo, y la primera Esc lo devuelve sin sacar lo que está al aire', async () => {
  await chooseVerse('sal 23 1');
  await operator.locator('#btn-aire').click();
  await expect(output.locator('.cef-body')).toContainText('pastor');
  const small = (await box('#vista-aire')).width;

  await operator.locator('#btn-solo-pantalla').click();
  for (const part of ['.drawer', 'aside', '#tira', '#tab-biblia', '#biblia-buscar'])
    await expect(operator.locator(part)).toBeHidden();
  expect((await box('#vista-aire')).width).toBeGreaterThan(small * 1.3);
  // Las flechas siguen pasando lo que está al aire.
  await operator.keyboard.press('ArrowRight');
  await expect(output.locator('.cef-title')).toContainText('Salmos 23:2');

  await operator.keyboard.press('Escape');
  await expect(operator.locator('.drawer')).toBeVisible();
  await expect(operator.locator('#tira')).toBeVisible();
  await operator.waitForTimeout(200);
  await expect(output.locator('.cef-title')).toContainText('Salmos 23:2');
  await operator.keyboard.press('Escape');
  await expect(output.locator('.cef-body')).toHaveText('');
});

test('Transmisión y Configuración se ven solas, sin la pantalla, y no cambian lo que está al aire', async () => {
  await chooseVerse('sal 23 1');
  await operator.locator('#btn-aire').click();
  for (const tab of ['transmision', 'configuracion']) {
    await operator.locator(`#tab-${tab}`).click();
    for (const part of ['.stage', 'aside', '#tira']) await expect(operator.locator(part)).toBeHidden();
    expect((await box('.drawer')).width).toBeGreaterThan((await operator.evaluate(() => innerWidth)) - 40);
    await operator.keyboard.press('ArrowRight');
  }
  await operator.waitForTimeout(200);
  await expect(output.locator('.cef-title')).toContainText('Salmos 23:1');
  await operator.locator('#tab-canciones').click();
  await expect(operator.locator('#vista-aire')).toBeVisible();
});

test('el buscador encuentra canciones y versículos a la vez', async () => {
  await operator.evaluate(async () => {
    await window.ceflyrics.songs.save({ title: 'Mañana clara', author: '', text: 'Uno\n\nDos' });
  });
  await operator.locator('#tab-medios').click();
  await operator.locator('#biblia-buscar').fill('manana');
  await expect(operator.locator('.drawer h2').first()).toHaveText('Resultados');
  await expect(operator.locator('[data-encontrada]')).toHaveText('Mañana clara');
  await expect(operator.locator('#biblia-versos .verse').first()).toBeVisible();
  // Enter abre la canción; una cita va siempre a la Biblia.
  await operator.locator('#biblia-buscar').press('Enter');
  await expect(operator.locator('#cancion-diapositivas')).toBeFocused();
  await expect(operator.locator('#cancion-diapositivas .slide')).toHaveCount(2);
  await chooseVerse('jn 3 16');
  await expect(operator.locator('#vista-previa .cef-title')).toContainText('Juan 3:16');
});

test('la tira pasa a la siguiente, y solo sale al aire si la anterior estaba', async () => {
  await chooseVerse('sal 23 1');
  await expect(operator.locator('.frame')).toHaveCount(6);
  await operator.locator('#btn-siguiente').click();
  await expect(operator.locator('#vista-previa .cef-title')).toContainText('Salmos 23:2');
  await expect(output.locator('.cef-body')).toHaveText('');
  await operator.locator('.frame').nth(3).dblclick();
  await expect(output.locator('.cef-title')).toContainText('Salmos 23:4');
  await operator.locator('#btn-siguiente').click();
  await expect(output.locator('.cef-title')).toContainText('Salmos 23:5');
  await expect(operator.locator('.frame.on-air')).toHaveCount(1);
});

test('escribir no dispara los atajos de una sola tecla', async () => {
  await chooseVerse('sal 23 1');
  await operator.locator('#btn-aire').click();
  await expect(output.locator('.cef-title')).toContainText('Salmos 23:1');

  const typeIn = async (field: string, text: string) => {
    const input = operator.locator(field);
    await input.fill('');
    await input.focus();
    await operator.keyboard.type(text);
    await operator.keyboard.press('ArrowLeft');
    await expect(input).toHaveValue(text);
    await expect(input).toBeFocused();
    await expect(operator.locator('html')).not.toHaveAttribute('data-solo-pantalla');
  };
  await typeIn('#biblia-buscar', 'Mateo 5 /m');
  await operator.locator('#biblia-buscar').fill('');
  await operator.locator('#tab-canciones').click();
  await operator.locator('#cancion-nueva').click();
  await typeIn('#cancion-letra', 'Mi voz // coro M');
  await operator.locator('#tab-texto').click();
  await typeIn('#cuerpo', 'Miércoles y/o domingo');
  await expect(output.locator('.cef-title')).toContainText('Salmos 23:1');
});

test('lo que se ocultó sigue oculto al cerrar y abrir', async () => {
  await operator.locator('#btn-ocultar-panel').click();
  await operator.locator('#btn-ocultar-menu').click();
  await app.close();
  await open();
  await expect(operator.locator('#btn-mostrar-menu')).toBeVisible();
  await expect(operator.locator('.drawer')).toBeHidden();
});

const invoke = (method: string, ...args: unknown[]) =>
  operator.evaluate(([method, args]) => (window as any).__TAURI__.core.invoke('call', { method, args }), [
    method,
    args,
  ] as const);

test('desde un atajo se pasa a los versículos de al lado', async () => {
  await invoke('shortcuts.add', 'verse:RV1909:43003016');
  // Recién buscado otro, el foco queda en la lista: las flechas tienen que seguir al atajo igual.
  await chooseVerse('sal 23 1');
  await expect(operator.locator('#barra-atajos [data-atajo-barra]')).toHaveCount(1);
  await operator.keyboard.press('Control+1');
  await expect(operator.locator('#vista-previa .cef-title')).toContainText('Juan 3:16');
  // El capítulo queda abierto en Biblia, con ese versículo marcado.
  await expect(operator.locator('#biblia-versos li.selected')).toContainText('Juan 3:16');
  await expect(operator.locator('#biblia-versos li')).toHaveCount(36);
  await operator.keyboard.press('ArrowRight');
  await expect(operator.locator('#vista-previa .cef-title')).toContainText('Juan 3:17');
  await operator.locator('#biblia-anterior').click();
  await expect(operator.locator('#vista-previa .cef-title')).toContainText('Juan 3:16');
  await expect(output.locator('.cef-body')).toHaveText('');

  // Con el atajo al aire, los de al lado también salen.
  await operator.locator('#barra-atajos [data-atajo-barra]').dblclick();
  await expect(output.locator('.cef-title')).toContainText('Juan 3:16');
  await operator.locator('#btn-siguiente').click();
  await expect(output.locator('.cef-title')).toContainText('Juan 3:17');
  await expect(operator.locator('#biblia-versos li.selected')).toContainText('Juan 3:17');
});

test('un medio cambia de nombre, y se ve en la barra, los atajos y la vista previa', async () => {
  const file = join(dir, 'IMG_20261224_193355.png');
  writeFileSync(file, PNG);
  await app.evaluate(({ dialog }, path) => {
    dialog.showOpenDialog = (async () => ({ canceled: false, filePaths: [path] })) as typeof dialog.showOpenDialog;
  }, file);
  await operator.locator('#tab-medios').click();
  await operator.locator('#medio-agregar').click();
  await operator.locator('#medios .item').click();
  await operator.locator('#medio-atajo').click();
  await expect(operator.locator('#barra-atajos .name')).toHaveText('IMG_20261224_193355.png');

  await operator.locator('#medio-renombrar').click();
  await expect(operator.locator('#medio-nombre')).toBeFocused();
  await expect(operator.locator('#medio-nombre')).toHaveValue('IMG_20261224_193355');
  await operator.locator('#medio-nombre').fill('   ');
  await operator.locator('#medio-nombre').press('Enter');
  await expect(operator.locator('#medio-mensaje')).toHaveText('Falta el nombre del archivo');
  await operator.locator('#medio-nombre').fill('  Fondo   de Navidad ');
  await operator.locator('#medio-nombre').press('Enter');
  await expect(operator.locator('#barra-atajos .name')).toHaveText('Fondo de Navidad');
  await expect(operator.locator('#medios .name')).toHaveText('Fondo de Navidad');
  await expect(operator.locator('aside .caption span').first()).toHaveText('Fondo de Navidad');
  await expect(operator.locator('#medio-nombre')).toHaveCount(0);
  await expect(operator.locator('#medio-mensaje')).toHaveCount(0);
});

test('el temporizador se saca y se detiene desde cualquier lado', async () => {
  const id = Number(await invoke('timers.save', { name: 'Ofrenda', kind: 'duration', seconds: 300 }));
  await invoke('timers.show', id, 'full');
  const strip = operator.locator('#en-marcha');
  const shown = output.locator('.cef-timer.cef-on');
  await expect(shown).toHaveCount(1);
  await expect(strip).toContainText('Ofrenda');
  await expect(strip.locator('time')).toHaveText(/^0[45]:\d\d$/);
  for (const tab of ['biblia', 'medios', 'transmision', 'configuracion', 'biblia']) {
    await operator.locator(`#tab-${tab}`).click();
    await expect(strip.locator('[data-detener]')).toBeInViewport({ ratio: 1 });
  }

  await strip.locator('[data-pausar]').click();
  await expect(strip.locator('[data-pausar]')).toHaveText('Seguir');
  await strip.locator('[data-pausar]').click();
  await expect(strip.locator('[data-pausar]')).toHaveText('Pausa');
  await strip.locator('[data-sacar]').click();
  await expect(shown).toHaveCount(0);
  // Sigue contando: se puede detener también con todo lo demás oculto.
  await expect(strip.locator('[data-sacar]')).toHaveCount(0);
  await operator.locator('#btn-solo-pantalla').click();
  await strip.locator('[data-detener]').click();
  await expect(strip).toBeHidden();
  await operator.keyboard.press('m');

  // A pantalla completa taparía lo que se manda al aire: lo nuevo lo saca, y sigue contando.
  await invoke('timers.show', id, 'full');
  await expect(shown).toHaveCount(1);
  await chooseVerse('sal 23 1');
  await operator.locator('#btn-aire').click();
  await expect(output.locator('.cef-text.cef-on')).toContainText('pastor');
  await expect(shown).toHaveCount(0);
  await expect(strip).toContainText('Ofrenda');
  // En la esquina no tapa nada: se queda.
  await invoke('timers.show', id, 'corner');
  await operator.locator('#btn-siguiente').click();
  await expect(output.locator('.cef-title')).toContainText('Salmos 23:2');
  await expect(shown).toHaveCount(1);
});

test('la casilla "Abrir con Windows" se anota en Windows y se borra', async () => {
  // Con datos de prueba se anota con otro nombre: no toca lo del programa instalado.
  const key = ['query', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run', '/v', 'CEFLYRICS pruebas'];
  const noted = () => spawnSync('reg', key, { encoding: 'utf8' }).stdout;
  await operator.locator('#tab-configuracion').click();
  const box = operator.locator('#abrir-con-windows');
  await expect(box).not.toBeChecked();
  await box.check();
  await expect.poll(noted).toContain('CEFLYRICS.exe"');
  expect(await invoke('startup.get')).toBe('true');
  await expect(box).toBeChecked();
  // En la ventana más chica entran todas las casillas.
  await operator.setViewportSize({ width: 960, height: 600 });
  await expect(operator.locator('#salida-sola')).toBeInViewport({ ratio: 1 });
  await box.uncheck();
  await expect.poll(noted).not.toContain('CEFLYRICS.exe');
});

// Mira la salida cuadro por cuadro mientras cambia lo proyectado.
const watchChange = async (action: () => Promise<unknown>) => {
  // Recién abierta, la ventana puede dibujar un cuadro por segundo: se espera a que dibuje parejo.
  await output.evaluate(async () => {
    let last = performance.now();
    for (let steady = 0; steady < 10;) {
      const now = await new Promise<number>((done) => requestAnimationFrame(() => done(performance.now())));
      steady = now - last < 50 ? steady + 1 : 0;
      last = now;
    }
  });
  await output.evaluate(() => {
    const view = window as any;
    view.__seen = [];
    view.__end = Infinity;
    const opacity = (selector: string) => {
      const element = document.querySelector(selector);
      return element ? Number(getComputedStyle(element).opacity) : null;
    };
    const look = () => {
      view.__seen.push({
        text: opacity('.cef-text'),
        media: opacity('.cef-media'),
        background: opacity('.cef-background'),
        oldText: opacity('.cef-old-text'),
        oldBody: document.querySelector('.cef-old-body')?.textContent ?? '',
        old: document.querySelectorAll('.cef-old').length,
      });
      if (performance.now() < view.__end) requestAnimationFrame(look);
      else view.__done = true;
    };
    view.__done = false;
    look();
  });
  await action();
  await output.evaluate(() => ((window as any).__end = performance.now() + 1500));
  await output.waitForFunction(() => (window as any).__done);
  return output.evaluate(() => (window as any).__seen as Record<string, any>[]);
};
const isHalf = (value: number | null) => value !== null && value > 0.05 && value < 0.95;

test('de una diapositiva a otra se pasa fundiendo, sin corte', async () => {
  const show = (body: string, value = '#102040') => {
    const background = { kind: 'css', value };
    return operator.evaluate(
      ([body, background]) =>
        (window as any).ceflyrics.dispatch({
          type: 'show-slide',
          slide: { body, title: '', theme: { ...(window as any).__theme, background } },
        }),
      [body, background] as const,
    );
  };
  const themes = JSON.parse((await invoke('themes.list')) as string);
  await operator.evaluate((theme) => ((window as any).__theme = theme), themes[0].theme);
  await show('Uno');
  await expect(output.locator('.cef-background')).toHaveCSS('opacity', '1');
  await expect(output.locator('.cef-text')).toHaveCSS('opacity', '1');
  await expect(output.locator('.cef-old')).toHaveCount(0);

  let seen = await watchChange(() => show('Dos'));
  expect(seen.some(({ text, oldText, oldBody }) => isHalf(text) && isHalf(oldText) && oldBody === 'Uno')).toBe(true);
  // El fondo es el mismo: no parpadea.
  expect(seen.every(({ background }) => background === 1)).toBe(true);
  expect(seen.at(-1)).toMatchObject({ text: 1, old: 0 });
  await expect(output.locator('.cef-body')).toHaveText('Dos');

  seen = await watchChange(() => show('Tres', '#802020'));
  expect(seen.some(({ background, old }) => isHalf(background) && old === 2)).toBe(true);
  expect(seen.at(-1)).toMatchObject({ text: 1, background: 1, old: 0 });

  // Mandar lo mismo de nuevo no mueve nada; quitarlo lo funde.
  seen = await watchChange(() => show('Tres', '#802020'));
  expect(seen.every(({ text, old }) => text === 1 && old === 0)).toBe(true);
  seen = await watchChange(() => operator.evaluate(() => (window as any).ceflyrics.dispatch({ type: 'clear' })));
  expect(seen.some(({ oldText, oldBody }) => isHalf(oldText) && oldBody === 'Tres')).toBe(true);
  expect(seen.at(-1)).toMatchObject({ text: 0, old: 0 });

  // Muy seguido no se acumula nada ni queda a medias.
  seen = await watchChange(async () => {
    for (let i = 0; i < 20; i++) await show(`Rápido ${i}`);
  });
  expect(seen.at(-1)).toMatchObject({ text: 1, old: 0 });
  await expect(output.locator('.cef-body')).toHaveText('Rápido 19');
});
