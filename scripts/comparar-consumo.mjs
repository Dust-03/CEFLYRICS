// Compara el consumo de dos versiones del programa ya armadas, con los mismos datos y el mismo recorrido.
//   node scripts/comparar-consumo.mjs <carpeta de datos de prueba> <vueltas> <programa> [argumentos]
// El de Electron se abre sin instalar (electron.exe .): el instalado ignora la carpeta de prueba y usa la de verdad.
// La carpeta tiene que ser de prueba: se copia antes de abrir. Suma todos los procesos de cada
// programa, con la memoria privada (la del Administrador de tareas), porque la compartida se contaría dos veces.
import { execFileSync, spawn } from 'node:child_process';
import { cpSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { chromium } from '@playwright/test';

const [seed, rounds, exe, ...args] = process.argv.slice(2);
const wait = (ms) => new Promise((done) => setTimeout(done, ms));
const PORT = 9333;

function usage(root) {
  const script = `$all = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,KernelModeTime,UserModeTime
$ids = @(${root}); do { $n = $ids.Count; $ids = @($all | ? { $ids -contains $_.ParentProcessId -or $ids -contains $_.ProcessId } | % { $_.ProcessId }) } while ($ids.Count -ne $n)
$cpu = ($all | ? { $ids -contains $_.ProcessId } | % { $_.KernelModeTime + $_.UserModeTime } | Measure-Object -Sum).Sum
$mem = (Get-CimInstance Win32_PerfRawData_PerfProc_Process -Property IDProcess,WorkingSetPrivate | ? { $ids -contains $_.IDProcess } | Measure-Object WorkingSetPrivate -Sum).Sum
"$cpu $mem $($ids.Count) $((Get-Date).Ticks)"`;
  const [cpu, memory, processes, at] = execFileSync('powershell.exe', ['-NoProfile', '-Command', script], {
    encoding: 'utf8',
  })
    .trim()
    .split(' ')
    .map(Number);
  return { cpu, memory, processes, at };
}

async function sample(root, seconds) {
  const before = usage(root);
  await wait(seconds * 1000);
  const after = usage(root);
  return {
    memoriaMB: Math.round(after.memory / 1048576),
    // Porcentaje de un núcleo: 100 es un núcleo entero.
    cpu: Number(((100 * (after.cpu - before.cpu)) / (after.at - before.at)).toFixed(1)),
    procesos: after.processes,
  };
}

async function measure() {
  const data = mkdtempSync(join(tmpdir(), 'cef-consumo-'));
  cpSync(seed, data, { recursive: true });
  const env = {
    ...process.env,
    CEF_USER_DATA: data,
    CEF_OUTPUT: 'window',
    CEF_LAN_PORT: '18990',
    CEF_LAN_PLAIN_PORT: '0',
  };
  const started = performance.now();
  const child = spawn(resolve(exe), [...args, `--remote-debugging-port=${PORT}`], {
    env: { ...env, CEF_DEBUG_PORT: String(PORT) },
  });
  try {
    const list = async () => (await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json()).map((page) => page.url);
    for (;;) {
      const urls = await list().catch(() => []);
      if (urls.some((url) => url.includes('operator')) && urls.some((url) => url.includes('output'))) break;
      if (performance.now() - started > 30000) throw new Error('No abrió');
      await wait(20);
    }
    const browser = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`);
    const page = (name) =>
      browser
        .contexts()[0]
        .pages()
        .find((candidate) => candidate.url().includes(name));
    const operator = page('operator');
    await operator.locator('button[data-book="43"]').waitFor();
    const result = { arranqueMs: Math.round(performance.now() - started) };
    await wait(5000);
    result.reposo = await sample(child.pid, 8);
    await operator.locator('#biblia-buscar').fill('jn 3 16');
    await operator.locator('[data-atajo="Juan 3:16"]').locator('xpath=..').locator('button').first().dblclick();
    await page('output').locator('.cef-body', { hasText: 'de tal manera' }).waitFor();
    await wait(1000);
    result.versiculo = await sample(child.pid, 6);
    await operator.locator('#tab-medios').click();
    await operator.locator('#medios .item').first().dblclick();
    await page('output').waitForFunction(() => document.querySelector('.cef-media video')?.currentTime > 0.5);
    result.video = await sample(child.pid, 10);
    result.cuadrosPerdidos = await page('output').evaluate(() => {
      const quality = document.querySelector('.cef-media video').getVideoPlaybackQuality();
      return `${quality.droppedVideoFrames} de ${quality.totalVideoFrames}`;
    });
    await browser.close();
    return result;
  } finally {
    child.kill();
    await wait(1500);
    rmSync(data, { recursive: true, force: true, maxRetries: 20, retryDelay: 200 });
  }
}

for (let round = 0; round < Number(rounds); round++) console.log(JSON.stringify(await measure()));
