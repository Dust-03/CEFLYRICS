// La ventana del proyector: solo dibuja lo que está al aire.
const render = window.CefMotor.output(document.getElementById('stage'));
let rev = -1;

function apply(state) {
  if (state.rev < rev) return;
  rev = state.rev;
  render(state);
  // Para medir en las pruebas cuánto tarda en llegar un cambio.
  window.__cefOutput = { rev, at: performance.timeOrigin + performance.now() };
}

// La misma página corre fuera del programa: ahí el estado llega por acá.
window.__cefApply = apply;
if (window.__TAURI__) {
  await window.__TAURI__.event.listen('state', ({ payload }) => apply(payload));
  apply(JSON.parse(await window.__TAURI__.core.invoke('call', { method: 'state.get', args: [] })));
}
