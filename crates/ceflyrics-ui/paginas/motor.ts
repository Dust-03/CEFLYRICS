// Lo que las pantallas en Rust toman de JavaScript: el motor de render, que es uno solo para el
// proyector, las teles y las vistas previas.
import '../../../src/renderer/fonts';
import { createRenderer } from '@render-engine/index';

(window as any).CefMotor = {
  // Solo la vista de lo que está al aire reproduce los videos, sin sonido. Las demás muestran su miniatura.
  preview: (stage: HTMLElement, now: () => number, playback: boolean) => {
    stage.replaceChildren();
    const render = createRenderer(stage, { playback, now });
    return (state: string) => render(JSON.parse(state));
  },
  output: (stage: HTMLElement) => createRenderer(stage, { audio: true }),
  animate: (node: Element, frames: string, options: string) => node.animate(JSON.parse(frames), JSON.parse(options)),
};
