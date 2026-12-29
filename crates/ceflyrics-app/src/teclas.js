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
      // Con un menú desplegado, Esc solo lo cierra: tampoco toca lo que está al aire.
      if (event.key === 'Escape' && CSS.supports('selector(:open)') && document.querySelector('select:open')) return;
      const button = buttons.find(({ key }) => key && key === event.key);
      if (event.key !== 'F11' && !button) {
        // F10 solo abre el menú de Windows de la ventana y deja la consola sin teclado.
        if (event.key === 'F10') event.preventDefault();
        return;
      }
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event.repeat) return;
      if (!button) windowAction('fullscreen');
      else if (button.action === 'clear') invoke('dispatch', { action: { type: 'clear' } });
      else invoke('dispatch', { action: { type: 'toggle-mode', mode: button.action } });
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
