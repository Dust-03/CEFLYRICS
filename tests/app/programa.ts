// Las mismas pruebas sirven para las dos versiones del programa: con CEF_RUST se abre el de Rust, y si
// no, el de Electron. Del de Rust se maneja su WebView2 por el puerto de depuración, y se le da la
// misma forma que tiene el de Electron para Playwright.
import { execFile, spawn } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer, type AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { promisify } from 'node:util';
import { _electron, chromium, type ElectronApplication, type Page } from '@playwright/test';

export const RUST_EXE = process.env.CEF_RUST && resolve(process.env.CEF_RUST);

type Launch = { args: string[]; env?: Record<string, string | undefined> };

export const electron = {
  launch: (options: Launch): Promise<ElectronApplication> =>
    RUST_EXE ? launchRust(RUST_EXE, options) : _electron.launch(options as Parameters<typeof _electron.launch>[0]),
};

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

async function released(folder: string) {
  for (let attempt = 0; attempt < 100; attempt++) {
    try {
      rmSync(join(folder, 'pantallas'), { recursive: true, force: true });
      return await wait(200);
    } catch {
      await wait(100);
    }
  }
}

async function freePort() {
  const server = createServer().listen(0, '127.0.0.1');
  await new Promise((done) => server.once('listening', done));
  const { port } = server.address() as AddressInfo;
  await new Promise((done) => server.close(done));
  return port;
}

// Lo que en Electron hace el preload.
function installBridge() {
  const { invoke } = (window as any).__TAURI__.core;
  const method =
    (name: string) =>
    async (...args: unknown[]) =>
      JSON.parse(await invoke('call', { method: name, args }));
  (window as any).ceflyrics = {
    dispatch: (action: unknown) => void invoke('dispatch', { action }),
    getState: method('state.get'),
    songs: {
      list: method('songs.list'),
      get: method('songs.get'),
      save: method('songs.save'),
      remove: method('songs.remove'),
    },
    themes: { list: method('themes.list'), save: method('themes.save'), assign: method('themes.assign') },
    keys: { get: method('keys.list'), save: method('keys.save') },
  };
}

// Mira o cambia una ventana desde afuera del programa, como la ve Windows.
const WIN32 = `
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public class W {
  public delegate bool Each(IntPtr h, IntPtr p); public struct R { public int L, T, Ri, B; }
  [DllImport("user32.dll")] public static extern bool EnumWindows(Each e, IntPtr p);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
}
'@
[void][W]::SetProcessDpiAwarenessContext([IntPtr]-4)
$script:h = [IntPtr]::Zero
[void][W]::EnumWindows({ param($h, $p) $id = 0; [void][W]::GetWindowThreadProcessId($h, [ref]$id)
  $s = New-Object Text.StringBuilder 200; [void][W]::GetWindowText($h, $s, 200)
  if ($id -eq PID_ -and $s.ToString() -eq 'TITLE_') { $script:h = $h; return $false }; return $true }, [IntPtr]::Zero)
$h = $script:h`;
const TITLES = { operator: 'CEFLYRICS', output: 'CEFLYRICS · Salida' };
const run = promisify(execFile);
async function win32(pid: number, target: keyof typeof TITLES, script: string) {
  const title = TITLES[target].replace('·', "' + [char]0xB7 + '");
  const code = WIN32.replace('PID_', String(pid)).replace("'TITLE_'", `('${title}')`);
  const encoded = Buffer.from(`${code}\n${script}`, 'utf16le').toString('base64');
  const { stdout } = await run('powershell.exe', ['-NoProfile', '-NonInteractive', '-EncodedCommand', encoded]);
  return stdout.trim();
}

// Sin carpeta propia, las pruebas de un archivo comparten una, como la de desarrollo de Electron. Nunca la de verdad.
let shared: string | undefined;
function sharedData() {
  if (!shared) {
    const folder = (shared = mkdtempSync(join(tmpdir(), 'cef-rust-datos-')));
    process.once('exit', () => rmSync(folder, { recursive: true, force: true }));
  }
  return shared;
}

async function launchRust(exe: string, { env = process.env }: Launch): Promise<ElectronApplication> {
  const port = await freePort();
  const own = mkdtempSync(join(tmpdir(), 'cef-rust-'));
  const answer = join(own, 'dialogo.txt');
  writeFileSync(answer, '');
  const data = env.CEF_USER_DATA ?? sharedData();
  // La primera vez, WebView2 tarda varios segundos en crear su perfil: con uno ya hecho se saltea.
  const profile = process.env.CEF_RUST_PERFIL;
  if (profile && !existsSync(join(data, 'pantallas'))) cpSync(profile, join(data, 'pantallas'), { recursive: true });
  const child = spawn(exe, [], {
    env: { ...env, CEF_USER_DATA: data, CEF_DIALOG_ANSWER: answer, CEF_DEBUG_PORT: String(port) },
    stdio: ['ignore', 'inherit', 'inherit'],
  });
  const exited = new Promise((done) => child.once('exit', done));
  // Antes de que cargue una pantalla, su página todavía es about:blank y Playwright queda atado a esa.
  // La dirección ya puede ser la nueva: hasta que cambia el título, no cargó.
  const expected = env.CEF_OUTPUT === 'window' ? 2 : 1;
  const hasLoaded = async () => {
    const pages = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()) as Record<string, string>[];
    const views = pages.filter(({ type }) => type === 'page');
    if (views.length < expected || views.some(({ url, title }) => url === 'about:blank' || title === 'about:blank'))
      throw new Error('Todavía no cargó');
  };
  // Una página que se cayó no le sirve más a Playwright: se le pregunta directo al puerto.
  const evaluateAfterCrash = async (view: string, expression: string) => {
    const pages = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()) as Record<string, string>[];
    const socket = new WebSocket(
      pages.find(({ type, url }) => type === 'page' && url.includes(view))!.webSocketDebuggerUrl,
    );
    const answer = new Promise<unknown>((done) => {
      socket.onopen = () => socket.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression } }));
      socket.onmessage = ({ data }) => done(JSON.parse(data).result?.result?.value ?? '');
    });
    try {
      return await Promise.race([answer, wait(1000).then(() => '')]);
    } finally {
      socket.close();
    }
  };
  const connect = async () => {
    for (let attempt = 0; ; attempt++) {
      try {
        await hasLoaded();
        return await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
      } catch (error) {
        if (attempt > 200 || child.exitCode !== null) {
          child.kill();
          throw error;
        }
        await wait(100);
      }
    }
  };
  const browser = await connect();
  const context = browser.contexts()[0];
  await context.addInitScript(installBridge);
  const ready = new WeakSet<Page>();
  const prepare = async (page: Page) => {
    // Recién abierta, la ventana puede estar pasando de about:blank a su página: se insiste.
    while (!page.isClosed() && !ready.has(page)) {
      try {
        await page.waitForLoadState('domcontentloaded');
        await page.evaluate(installBridge);
        ready.add(page);
      } catch {
        await wait(50);
      }
    }
  };
  const pages = () => context.pages().filter((page) => page.url().startsWith('http://tauri.localhost/'));
  const watch = (page: Page) => void prepare(page);
  context.on('page', watch);
  context.pages().forEach(watch);
  const windows = () => pages().filter((page) => ready.has(page));
  const nameOf = (page: Page) => (page.url().includes('output') ? 'output' : 'operator');

  const pending: Promise<unknown>[] = [];
  const later = <T>(work: Promise<T>) => (pending.push(work), work);
  const windowOf = (page: Page) => {
    const native = (script: string) => win32(child.pid!, nameOf(page), script);
    let keys = Promise.resolve();
    return {
      isVisible: async () => (await native('[W]::IsWindowVisible($h)')) === 'True',
      isMinimized: async () => (await native('[W]::IsIconic($h)')) === 'True',
      minimize: () => native('[void][W]::ShowWindow($h, 6)'),
      isFullScreen: () => page.evaluate(() => innerWidth === screen.width && innerHeight === screen.height),
      setContentSize: (width: number, height: number) =>
        later(
          native(`$o = New-Object W+R; $i = New-Object W+R; [void][W]::GetWindowRect($h, [ref]$o); [void][W]::GetClientRect($h, [ref]$i)
[void][W]::SetWindowPos($h, 0, 0, 0, ${width} + $o.Ri - $o.L - $i.Ri, ${height} + $o.B - $o.T - $i.B, 0x16)`),
        ),
      webContents: {
        getURL: () => page.url(),
        once: (_event: 'render-process-gone', done: () => void) => void page.once('crash', done),
        forcefullyCrashRenderer: async () =>
          (await context.newCDPSession(page)).send('Page.crash').catch(() => {
            // Se cayó antes de contestar.
          }),
        isCrashed: () => false,
        isLoading: () => false,
        executeJavaScript: (code: string) => evaluateAfterCrash(nameOf(page), code),
        sendInputEvent: ({ type, keyCode }: { type: string; keyCode: string }) => {
          keys = keys.then(() => (type === 'keyDown' ? page.keyboard.down(keyCode) : page.keyboard.up(keyCode)));
          later(keys);
        },
        // Se le da a todo lo que escucha, y falla en lo que espera otro aviso: solo cuenta el que lo entiende.
        send: (channel: string, payload: unknown) =>
          later(
            page.evaluate(
              ([event, value]) => {
                const { callbacks } = (window as any).__TAURI_INTERNALS__;
                for (const callback of [...callbacks.values()]) {
                  try {
                    callback({ event, payload: value, id: 0 });
                  } catch {
                    // Era para otro aviso.
                  }
                }
              },
              [channel, payload],
            ),
          ),
      },
    };
  };

  const operator = () => windows().find((page) => nameOf(page) === 'operator')!;
  // Avisa de cada pedido de ese tipo que hace la consola.
  const spy = async (method: string, seen: () => void) => {
    await operator().exposeFunction('__seen', seen);
    await operator().evaluate((name) => {
      const tauri = (window as any).__TAURI__;
      const invoke = (command: string, args?: { method?: string }) => {
        if (args?.method === name) (window as any).__seen();
        return tauri.core.invoke(command, args);
      };
      // `core` no se deja cambiar: se pone otro en su lugar.
      (window as any).__TAURI__ = { ...tauri, core: { ...tauri.core, invoke } };
    }, method);
  };

  let closed: Promise<void> | undefined;
  const app = {
    process: () => child,
    windows,
    firstWindow: async () => {
      while (!windows().length) await wait(25);
      return windows()[0];
    },
    browserWindow: async (page: Page) => ({
      evaluate: (action: (window: ReturnType<typeof windowOf>) => unknown) => action(windowOf(page)),
    }),
    evaluate: async (action: (electron: unknown, arg: unknown) => unknown, arg: unknown) => {
      const dialog: Record<string, () => Promise<{ filePath?: string; filePaths?: string[] }>> = {};
      const displays = await operator().evaluate(async () => {
        const text = await (window as any).__TAURI__.core.invoke('call', { method: 'output.info', args: [] });
        return JSON.parse(text).displays as number;
      });
      const result = await action(
        {
          dialog,
          screen: { getAllDisplays: () => Array.from({ length: displays }) },
          BrowserWindow: { getAllWindows: () => windows().map(windowOf) },
          ipcMain: {
            _invokeHandlers: {
              get: () => () => {},
              set: (channel: string, handler: () => void) => later(spy(channel.replace(':', '.'), () => handler())),
            },
          },
        },
        arg,
      );
      await Promise.all(pending.splice(0));
      for (const show of Object.values(dialog)) {
        const { filePath, filePaths = [filePath!] } = await show();
        writeFileSync(answer, filePaths.join('\n'));
      }
      return result;
    },
    close: () =>
      (closed ??= (async () => {
        const operator = pages().find((page) => page.url().includes('operator'));
        operator
          ?.evaluate(() => (window as any).__TAURI__.core.invoke('window_action', { action: 'close' }))
          .catch(() => {});
        const clean = await Promise.race([exited.then(() => true), wait(8000)]);
        await browser.close().catch(() => {});
        if (!clean) {
          child.kill();
          await exited;
        }
        // Los procesos de WebView2 sueltan la carpeta un instante después.
        await released(data);
        rmSync(own, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
        if (!clean) throw new Error('El programa no se cerró solo');
      })()),
  };
  return app as unknown as ElectronApplication;
}
