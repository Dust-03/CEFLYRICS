import { resolve } from 'node:path';
import { defineConfig } from 'vite';

// El motor de render y las fuentes para las pantallas en Rust. La página de las teles va aparte
// (vite.lan.config.ts), porque tiene que entenderla un navegador viejo.
export default defineConfig({
  base: './',
  resolve: {
    alias: {
      '@shared': resolve('src/shared'),
      '@render-engine': resolve('packages/render-engine/src'),
    },
  },
  build: {
    outDir: 'out-rust/motor',
    emptyOutDir: true,
    assetsDir: '',
    assetsInlineLimit: 0,
    cssCodeSplit: true,
    rollupOptions: {
      input: {
        motor: resolve('crates/ceflyrics-ui/paginas/motor.ts'),
        consola: resolve('crates/ceflyrics-ui/paginas/consola.css'),
      },
      output: {
        entryFileNames: '[name].js',
        assetFileNames: ({ names }) => (names[0]?.endsWith('.css') ? '[name][extname]' : '[name]-[hash][extname]'),
      },
    },
  },
});
