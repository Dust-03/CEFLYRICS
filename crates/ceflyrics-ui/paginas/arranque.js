// El nombre del programa a cargar (operator o control) viene en la propia etiqueta de la página.
const { screen } = document.querySelector('meta[name=pantalla]').dataset;
const { default: init } = await import(`./${screen}.js`);
await init({ module_or_path: new URL(`./${screen}_bg.wasm`, import.meta.url) });
