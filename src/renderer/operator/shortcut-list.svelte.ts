// Lo que comparten las dos listas de atajos (la pestaña y la barra de arriba): tipos y arrastre.
import type { Shortcut } from '@shared/api';

export const KIND_FILTERS = [
  { id: 'song', label: 'Canciones' },
  { id: 'verse', label: 'Versículos' },
  { id: 'image', label: 'Fotos' },
  { id: 'video', label: 'Videos' },
] as const;

const TYPE_NAMES = { song: 'Canción', verse: 'Versículo', image: 'Foto', video: 'Video' };

export const kindOf = (shortcut: Shortcut) => shortcut.media?.kind ?? shortcut.kind;

export const typeName = (shortcut: Shortcut) => {
  const kind = kindOf(shortcut);
  return TYPE_NAMES[kind === 'media' ? 'image' : kind];
};

const HOLD_MS = 250;
const MOVE_TOLERANCE_PX = 8;

// Mantener apretado y arrastrar para reordenar. `attribute` es el atributo con el id en cada ficha.
export function reorderDrag(options: {
  attribute: string;
  items: () => Shortcut[];
  save: (ids: number[]) => Promise<void>;
  onStart?: () => void;
}) {
  // Mientras se arrastra, el orden nuevo vive acá; se guarda al soltar.
  let draft = $state<Shortcut[] | null>(null);
  let draggingId = $state<number>();
  let justDragged = false;
  let pressAt = { x: 0, y: 0 };
  let hold: ReturnType<typeof setTimeout> | undefined;

  return {
    get items() {
      return draft ?? options.items();
    },
    get draggingId() {
      return draggingId;
    },
    // Soltar después de arrastrar no cuenta como clic.
    get justDragged() {
      return justDragged;
    },
    press(event: PointerEvent, shortcut: Shortcut, allowed: boolean) {
      justDragged = false;
      if (!allowed || event.button !== 0) return;
      const card = event.currentTarget as HTMLElement;
      pressAt = { x: event.clientX, y: event.clientY };
      hold = setTimeout(() => {
        draggingId = shortcut.id;
        draft = [...options.items()];
        options.onStart?.();
        card.setPointerCapture(event.pointerId);
      }, HOLD_MS);
    },
    move(event: PointerEvent) {
      if (draggingId === undefined) {
        if (Math.hypot(event.clientX - pressAt.x, event.clientY - pressAt.y) > MOVE_TOLERANCE_PX) clearTimeout(hold);
        return;
      }
      const over = document.elementFromPoint(event.clientX, event.clientY)?.closest(`[${options.attribute}]`);
      const targetId = Number(over?.getAttribute(options.attribute));
      if (!draft || !targetId || targetId === draggingId) return;
      const from = draft.findIndex((item) => item.id === draggingId);
      const to = draft.findIndex((item) => item.id === targetId);
      const next = [...draft];
      next.splice(to, 0, ...next.splice(from, 1));
      draft = next;
    },
    async release() {
      clearTimeout(hold);
      if (draggingId === undefined) return;
      justDragged = true;
      draggingId = undefined;
      if (draft) await options.save(draft.map((item) => item.id));
      draft = null;
    },
    cancel() {
      clearTimeout(hold);
      draggingId = undefined;
      draft = null;
    },
  };
}
