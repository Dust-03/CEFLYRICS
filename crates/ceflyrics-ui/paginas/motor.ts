// Lo que las pantallas en Rust toman de JavaScript: el motor de render, que es uno solo para el
// proyector, las teles y las vistas previas.
import '../../../src/renderer/fonts';
import { createRenderer } from '@render-engine/index';

(window as any).CefMotor = {
  // Las vistas previas no reproducen los videos: muestran su primer cuadro.
  preview: (stage: HTMLElement, now: () => number) => {
    stage.replaceChildren();
    const render = createRenderer(stage, { playback: false, now });
    return (state: string) => render(JSON.parse(state));
  },
  output: (stage: HTMLElement) => createRenderer(stage, { audio: true }),
  animate: (node: Element, frames: string, options: string) => node.animate(JSON.parse(frames), JSON.parse(options)),
};
