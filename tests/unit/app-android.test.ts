import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';

// Un error de sintaxis deja la app del celular clavada en «Buscando la PC» y ningún otro control lo ve.
test('el código de la pantalla de inicio de Android se puede leer', () => {
  const html = readFileSync('android/app/src/main/assets/inicio.html', 'utf8');
  const code = /<script>([\s\S]*?)<\/script>/.exec(html)?.[1];
  expect(code).toBeTruthy();
  expect(() => new Function(code!)).not.toThrow();
});
