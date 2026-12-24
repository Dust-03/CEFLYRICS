<script lang="ts">
  import type { Shortcut } from '@shared/api';
  import type { Slide } from '@shared/state';
  import Icon from './Icon.svelte';
  import Screen from './Screen.svelte';
  import { KIND_FILTERS, kindOf, reorderDrag, typeName } from './shortcut-list.svelte';

  type Props = {
    shortcuts: Shortcut[];
    aspect?: string;
    // La diapositiva ya con su estilo, tal como saldría al aire.
    slideOf: (shortcut: Shortcut) => Slide;
    onUse: (shortcut: Shortcut) => void;
    onAir: (shortcut: Shortcut) => void;
    onManage: () => void;
    onReorder: (ids: number[]) => Promise<void>;
  };
  let { shortcuts, aspect, slideOf, onUse, onAir, onManage, onReorder }: Props = $props();

  const PREVIEW_WIDTH = 280;

  // "Todo" queda solo en la pestaña Atajos.
  type Filter = (typeof KIND_FILTERS)[number]['id'];

  let chosen = $state<Filter>();
  // Hasta que se elija uno, el primer tipo que tenga atajos.
  const filter = $derived(
    chosen ?? KIND_FILTERS.find((option) => shortcuts.some((item) => kindOf(item) === option.id))?.id ?? 'song',
  );
  let hovered = $state<{ shortcut: Shortcut; left: number } | null>(null);

  const drag = reorderDrag({
    attribute: 'data-atajo-barra',
    items: () => shortcuts,
    save: (ids) => onReorder(ids),
    onStart: () => (hovered = null),
  });

  // Se reordena dentro del tipo: los de otros tipos no se mueven entre sí.
  const visible = $derived(drag.items.filter((shortcut) => kindOf(shortcut) === filter));

  function show(shortcut: Shortcut, chip: HTMLElement) {
    const { left, width } = chip.getBoundingClientRect();
    const center = left + width / 2 - PREVIEW_WIDTH / 2;
    hovered = { shortcut, left: Math.max(8, Math.min(center, window.innerWidth - PREVIEW_WIDTH - 8)) };
  }

  // "Lucas 9:23 · RVR1960": en la barra va solo la cita; la versión se ve en la vista previa.
  const nameOf = (shortcut: Shortcut) =>
    shortcut.kind === 'verse' ? shortcut.title.replace(/ · [^·]*$/, '') : shortcut.title;

  // Con la rueda del mouse se recorren los atajos que no entran.
  function onWheel(event: WheelEvent) {
    const bar = event.currentTarget as HTMLElement;
    if (!event.deltaY || bar.scrollWidth <= bar.clientWidth) return;
    event.preventDefault();
    bar.scrollLeft += event.deltaY;
  }

  // En pantalla completa Windows oculta sus botones, aunque el lugar se siga informando como ocupado.
  let innerWidth = $state(window.innerWidth);
  let innerHeight = $state(window.innerHeight);
  const fullscreen = $derived(innerWidth === screen.width && innerHeight === screen.height);
</script>

<svelte:window bind:innerWidth bind:innerHeight />

<header class="titlebar" class:fullscreen>
  <span class="label">Atajos</span>
  {#if shortcuts.length}
    <select
      id="barra-atajos-filtro"
      aria-label="Qué atajos mostrar"
      value={filter}
      onchange={(event) => (chosen = event.currentTarget.value as Filter)}
    >
      {#each KIND_FILTERS as option (option.id)}
        <option value={option.id}>{option.label}</option>
      {/each}
    </select>
  {/if}
  <div class="chips" id="barra-atajos" role="toolbar" aria-label="Atajos" onwheel={onWheel}>
    {#each visible as shortcut (shortcut.id)}
      <button
        class="chip"
        class:dragging={shortcut.id === drag.draggingId}
        class:verse={shortcut.kind === 'verse'}
        data-atajo-barra={shortcut.id}
        title="Mantené apretado y arrastrá para reordenar"
        onclick={() => drag.justDragged || onUse(shortcut)}
        ondblclick={() => drag.justDragged || onAir(shortcut)}
        onpointerdown={(event) => drag.press(event, shortcut, visible.length > 1)}
        onpointermove={drag.move}
        onpointerup={drag.release}
        onpointercancel={drag.cancel}
        onmouseenter={(event) => drag.draggingId === undefined && show(shortcut, event.currentTarget)}
        onmouseleave={() => (hovered = null)}
        onfocus={(event) => show(shortcut, event.currentTarget)}
        onblur={() => (hovered = null)}
      >
        <span class="thumb">
          {#if shortcut.media && (shortcut.media.thumb || shortcut.media.kind === 'image')}
            <img
              src={shortcut.media.thumb ?? shortcut.media.url}
              alt=""
              loading="lazy"
              decoding="async"
              draggable="false"
            />
          {:else if shortcut.media}
            <video src={`${shortcut.media.url}#t=1`} preload="metadata" muted></video>
          {:else}
            <Icon name={shortcut.kind === 'song' ? 'songs' : 'bible'} />
          {/if}
        </span>
        <span class="name">{nameOf(shortcut)}</span>
      </button>
    {:else}
      {#if shortcuts.length}
        <span class="chip empty">No hay atajos de este tipo</span>
      {:else}
        <button class="chip empty" onclick={onManage}>
          <span class="thumb"><Icon name="star" /></span>
          <span class="name">Marcá ★ un versículo, canción o medio para tenerlo acá</span>
        </button>
      {/if}
    {/each}
  </div>
</header>

{#if hovered}
  <div class="peek" style:left={`${hovered.left}px`} style:width={`${PREVIEW_WIDTH}px`} role="tooltip">
    <Screen id="vista-atajo" {aspect} state={{ slide: slideOf(hovered.shortcut), mode: 'live' }} />
    <div class="peek-info">
      <strong>{hovered.shortcut.title}</strong>
      <span>{typeName(hovered.shortcut)}</span>
    </div>
    <small>
      {hovered.shortcut.kind === 'song' ? 'Clic: abrir la canción' : 'Clic: vista previa · Doble clic: al aire'}
    </small>
  </div>
{/if}

<style>
  /* Se arrastra la ventana desde la barra. A la derecha se deja justo el lugar de los botones de
     Windows (minimizar, maximizar, cerrar), que cambia con la escala de la pantalla. */
  .titlebar {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 38px;
    padding: 0 calc(100vw - env(titlebar-area-x, 0px) - env(titlebar-area-width, 100vw) + 12px) 0 12px;
    background: var(--surface);
    border-bottom: 1px solid var(--line);
    -webkit-app-region: drag;
    user-select: none;
  }

  .titlebar.fullscreen {
    padding-right: 12px;
  }

  .label {
    flex: none;
    font-size: 12px;
    font-weight: 650;
    color: var(--muted);
  }

  select {
    flex: none;
    height: 28px;
    padding: 0 8px;
    font-size: 12px;
    background: var(--surface-2);
    border-color: transparent;
    border-radius: 999px;
    -webkit-app-region: no-drag;
  }

  .chips {
    display: flex;
    gap: 6px;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }

  /* Los atajos se achican para entrar todos; si ni así entran, se recorren con la rueda. */
  .chip {
    display: flex;
    flex: 0 1 auto;
    align-items: center;
    gap: 6px;
    min-width: 110px;
    max-width: 240px;
    height: 28px;
    padding: 0 10px 0 4px;
    font-size: 12px;
    background: var(--button);
    border-radius: 999px;
    -webkit-app-region: no-drag;
  }

  /* Una cita cortada no sirve: el versículo siempre se ve entero. */
  .chip.verse {
    min-width: max-content;
  }

  .chip:hover {
    background: color-mix(in srgb, var(--accent) 14%, var(--button));
  }

  .chip.dragging {
    outline: 2px solid var(--accent);
    cursor: grabbing;
  }

  .chip.empty {
    max-width: none;
    color: var(--muted);
  }

  .thumb {
    display: grid;
    place-items: center;
    flex: none;
    width: 30px;
    height: 20px;
    overflow: hidden;
    color: var(--accent);
    background: var(--bg);
    border-radius: 5px;
  }

  .thumb :global(svg) {
    width: 15px;
    height: 15px;
  }

  .thumb img,
  .thumb video {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .peek {
    position: fixed;
    top: 42px;
    z-index: 50;
    display: grid;
    gap: 6px;
    padding: 8px;
    background: var(--surface);
    border: 1px solid var(--line);
    border-radius: var(--radius-lg);
    pointer-events: none;
    animation: peek-in 0.14s ease-out;
  }

  .peek-info {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    font-size: 13px;
  }

  .peek-info strong {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .peek-info span,
  .peek small {
    flex: none;
    font-size: 11px;
    color: var(--muted);
  }

  @keyframes peek-in {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
</style>
