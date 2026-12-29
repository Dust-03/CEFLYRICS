import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import { electron, RUST_EXE } from './programa';

// Abre la salida de verdad: en una PC con dos monitores se ve unos segundos en el segundo.
test('con dos monitores la salida va a pantalla completa en el que no es el principal', async () => {
  test.skip(!!RUST_EXE, 'Usa funciones de Electron: la de abajo mira lo mismo desde las páginas');
  const env = { ...process.env } as Record<string, string>;
  delete env.CEF_OUTPUT;
  const app = await electron.launch({ args: ['.'], env });
  await app.firstWindow();

  const displays = await app.evaluate(({ screen }) => screen.getAllDisplays().length);
  if (displays < 2) {
    await app.close();
    test.skip(true, 'Hace falta un segundo monitor');
  }

  await expect.poll(() => app.windows().length).toBe(2);
  // La salida a veces carga primero.
  const operator = app.windows().find((w) => w.url().includes('operator'))!;
  await expect(operator.locator('#estado-salida')).toHaveText('Salida en el segundo monitor');
  // Entrar en pantalla completa lleva un momento, más en una PC cargada.
  await expect
    .poll(() =>
      app.evaluate(({ BrowserWindow }) =>
        BrowserWindow.getAllWindows()
          .find((w) => w.webContents.getURL().includes('output'))!
          .isFullScreen(),
      ),
    )
    .toBe(true);

  const placement = await app.evaluate(({ BrowserWindow, screen }) => {
    const windows = BrowserWindow.getAllWindows();
    const output = windows.find((w) => w.webContents.getURL().includes('output'))!;
    const operator = windows.find((w) => w.webContents.getURL().includes('operator'))!;
    const primary = screen.getPrimaryDisplay();
    return {
      fullscreen: output.isFullScreen(),
      outputDisplay: screen.getDisplayMatching(output.getBounds()).id,
      outputBounds: output.getBounds(),
      displayBounds: screen.getDisplayMatching(output.getBounds()).bounds,
      operatorDisplay: screen.getDisplayMatching(operator.getBounds()).id,
      primary: primary.id,
    };
  });
  console.log('Ubicación:', placement);

  expect(placement.fullscreen).toBe(true);
  expect(placement.outputDisplay).not.toBe(placement.primary);
  expect(placement.operatorDisplay).toBe(placement.primary);
  expect(placement.outputBounds).toEqual(placement.displayBounds);

  // Si la tele cambia de resolución, Windows no mueve la ventana: la tiene que acomodar la app.
  await app.evaluate(({ BrowserWindow, screen }) => {
    const output = BrowserWindow.getAllWindows().find((w) => w.webContents.getURL().includes('output'))!;
    output.setFullScreen(false);
    const { x, y } = output.getBounds();
    output.setBounds({ x, y, width: 800, height: 450 });
    screen.emit('display-metrics-changed', {}, ['bounds']);
  });
  await expect
    .poll(() =>
      app.evaluate(({ BrowserWindow, screen }) => {
        const output = BrowserWindow.getAllWindows().find((w) => w.webContents.getURL().includes('output'))!;
        const bounds = output.getBounds();
        return output.isFullScreen() && bounds.width === screen.getDisplayMatching(bounds).bounds.width;
      }),
    )
    .toBe(true);
  await expect(operator.locator('#salida-resolucion')).toHaveText(
    `${placement.displayBounds.width} × ${placement.displayBounds.height}`,
  );

  await app.close();
});

test('en Rust, la salida ocupa entero el monitor que no es el principal, y se abre sola solo si se pide', async () => {
  test.skip(!RUST_EXE, 'Es para la versión en Rust');
  const folder = mkdtempSync(join(tmpdir(), 'cef-monitores-'));
  const env = { ...process.env, CEF_USER_DATA: folder } as Record<string, string>;
  delete env.CEF_OUTPUT;
  let app = await electron.launch({ args: ['.'], env });
  try {
    let operator = await app.firstWindow();
    // Apagada de fábrica; lo elegido queda al cerrar.
    const alone = () => operator.locator('#salida-sola');
    await expect(operator.locator('#btn-salida')).toHaveText('Abrir salida');
    await operator.waitForTimeout(1500);
    expect(app.windows()).toHaveLength(1);
    await operator.locator('#tab-configuracion').click();
    await expect(alone()).not.toBeChecked();
    await alone().check();
    await expect(alone()).toBeChecked();
    const saved = () =>
      operator.evaluate(() => (window as any).__TAURI__.core.invoke('call', { method: 'output.auto', args: [] }));
    await expect.poll(saved).toBe('true');
    await expect(alone()).toBeChecked();
    await app.close();
    app = await electron.launch({ args: ['.'], env });
    // La salida a veces carga primero.
    const isConsole = (page: { url(): string }) => page.url().includes('operator');
    await expect.poll(() => app.windows().some(isConsole)).toBe(true);
    operator = app.windows().find(isConsole)!;
    await expect(alone()).toBeChecked();
    test.skip(!(await operator.evaluate(() => (screen as any).isExtended)), 'Hace falta un segundo monitor');
    await expect.poll(() => app.windows().length).toBe(2);
    const find = (name: string) => app.windows().find((w) => w.url().includes(name))!;
    await expect(find('operator').locator('#estado-salida')).toHaveText('Salida en el segundo monitor');
    // La esquina del principal es el (0, 0) de Windows.
    const place = (name: string) =>
      find(name).evaluate(() => {
        const { availLeft, availTop } = screen as any;
        return {
          primary: availLeft === 0 && availTop === 0,
          full: innerWidth === screen.width && innerHeight === screen.height,
        };
      });
    await expect.poll(() => place('output')).toEqual({ primary: false, full: true });
    expect((await place('operator')).primary).toBe(true);
  } finally {
    await app.close();
    rmSync(folder, { recursive: true, force: true });
  }
});
