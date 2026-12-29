// Corre en la consola y en la salida antes que la página: los botones de salida tienen que andar con
// cualquiera de las dos al frente y con cualquier foco.
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const windowAction = (action) => invoke('window_action', { action });
  let buttons = [];

  invoke('call', { method: 'keys.list', args: [] }).then((value) => (buttons = JSON.parse(value)));
  listen('keys', ({ payload }) => (buttons = payload));

  addEventListener(
    'keydown',
    (event) => {
      // Con todos los menús ocultos, Esc los devuelve: lo que está al aire no se toca hasta la segunda.
      if (event.key === 'Escape' && document.documentElement.hasAttribute('data-solo-pantalla')) {
        event.preventDefault();
        event.stopImmediatePropagation();
        if (!event.repeat) dispatchEvent(new Event('cef-mostrar-todo'));
        return;
      }
      // Con el aviso de versión nueva a la vista, Esc lo cierra.
      const close = event.key === 'Escape' && document.querySelector('#actualizacion [data-cerrar]');
      if (close) {
        event.preventDefault();
        event.stopImmediatePropagation();
        if (!event.repeat) close.click();
        return;
      }
      // Con un menú desplegado, Esc solo lo cierra: tampoco toca lo que está al aire.
      if (event.key === 'Escape' && CSS.supports('selector(:open)') && document.querySelector('select:open')) return;
      // Configuración está esperando la tecla nueva de un botón: ninguna hace lo suyo.
      if (document.documentElement.hasAttribute('data-eligiendo-tecla')) return;
      const isLetter = event.key.length === 1;
      const pressed = isLetter ? event.key.toUpperCase() : event.key;
      // Una letra o un número en un campo es para escribir, y con Ctrl, Alt o Windows es otro atajo.
      const isFree =
        !(event.ctrlKey || event.altKey || event.metaKey) &&
        !(isLetter && event.target.closest?.('input, textarea, select'));
      const index = isFree ? buttons.findIndex(({ key }) => key && key === pressed) : -1;
      if (event.key !== 'F11' && index < 0) {
        // F10 solo abre el menú de Windows de la ventana y deja la consola sin teclado.
        if (event.key === 'F10') event.preventDefault();
        return;
      }
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event.repeat) return;
      if (index < 0) windowAction('fullscreen');
      else invoke('dispatch', { action: { type: 'press-button', index } });
    },
    true,
  );

  addEventListener('contextmenu', (event) => event.preventDefault());

  // La ventana se arrastra desde donde la consola lo marque, menos desde sus botones.
  const canDrag = (event) =>
    event.button === 0 &&
    event.target.closest?.('[data-arrastrar]') &&
    !event.target.closest('button, select, input, a');
  addEventListener('mousedown', (event) => {
    if (!canDrag(event)) return;
    event.preventDefault();
    windowAction(event.detail === 2 ? 'maximize' : 'drag');
  });
})();
