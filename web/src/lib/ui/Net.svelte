<script lang="ts">
  import type { Face } from '../api/Face';
  import { COLOR_NAMES, COLORS, FACE_NAMES, LETTER_COLORS } from '../cube/colors.ts';
  import { faceOf, isFace } from '../cube/cube.ts';
  import { type Scheme, USUAL } from '../cube/scheme.ts';
  import { prefs } from '../state/app.svelte.ts';
  import { neighbor, SPOTS } from './net.ts';

  interface Props {
    /** 54 letters. Anything that isn't a face is drawn gray. */
    cube: string | null;
    /** How the cube is held. White up and green in front if left out. */
    scheme?: Scheme;
    label: string;
    selected?: number | null;
    /** Stickers to point out, such as doubtful ones. */
    marked?: readonly number[];
    /** Makes the stickers buttons. Centers can be left out with `centers`. */
    onpick?: (sticker: number) => void;
    onletter?: (sticker: number, face: Face) => void;
    centers?: boolean;
    /** Also picks stickers that the pointer is dragged across. */
    brush?: boolean;
  }
  let { cube, scheme = USUAL, label, selected = null, marked = [], onpick, onletter, centers = true, brush = false }: Props = $props();

  let focus = $state(0);
  let grid = $state<HTMLElement>();
  /** The usual letter of the color at a sticker. */
  const letterAt = (i: number): Face | null => {
    const c = cube?.[i];
    return isFace(c) ? scheme[c] : null;
  };
  const describe = (i: number) => {
    const face = letterAt(i);
    const where = `${FACE_NAMES[faceOf(i)]} ${(i % 9) + 1}`;
    return `${where}, ${face ? COLOR_NAMES[face] : 'unknown'}${marked.includes(i) ? ', marked' : ''}`;
  };
  function keys(e: KeyboardEvent) {
    const to = neighbor(focus, e.key);
    if (to !== null) {
      e.preventDefault();
      focus = to;
      grid?.querySelector<HTMLElement>(`[data-sticker="${to}"]`)?.focus();
      return;
    }
    const letter = e.key.toUpperCase();
    if (onletter && isFace(letter) && !e.ctrlKey && !e.metaKey && !e.altKey) onletter(focus, letter);
  }
  let painting = false;
  function over(e: PointerEvent) {
    if (!painting || !brush) return;
    const under = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-sticker]');
    if (under && grid?.contains(under) && !(under as HTMLButtonElement).disabled) onpick?.(Number(under.dataset['sticker']));
  }
</script>

<svelte:window onpointerup={() => (painting = false)} onpointercancel={() => (painting = false)} />

{#snippet face(i: number)}
  {const f = $derived(letterAt(i))}
  {#if f && prefs.letters}<span style:color={LETTER_COLORS[f]}>{f}</span>{/if}
{/snippet}

{#if onpick}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class={['net', { brush }]}
    role="group"
    aria-label="{label}. Arrow keys move between stickers."
    bind:this={grid}
    onkeydown={keys}
    onpointerdown={() => (painting = true)}
    onpointermove={over}
  >
    {#each SPOTS as spot, i (i)}
      {const f = $derived(letterAt(i))}
      <button
        type="button"
        data-sticker={i}
        style:grid-column={spot.column + 1}
        style:grid-row={spot.row + 1}
        style:--color={f ? COLORS[f] : null}
        class={{ unknown: !f, marked: marked.includes(i), selected: selected === i }}
        aria-label={describe(i)}
        aria-pressed={selected === i}
        tabindex={focus === i ? 0 : -1}
        aria-disabled={!centers && i % 9 === 4}
        onfocus={() => (focus = i)}
        onclick={() => (centers || i % 9 !== 4) && onpick(i)}
      >
        {@render face(i)}
      </button>
    {/each}
  </div>
{:else}
  <div class="net" role="img" aria-label={label}>
    {#each SPOTS as spot, i (i)}
      {const f = $derived(letterAt(i))}
      <div
        style:grid-column={spot.column + 1}
        style:grid-row={spot.row + 1}
        style:--color={f ? COLORS[f] : null}
        class={{ unknown: !f, marked: marked.includes(i) }}
      >
        {@render face(i)}
      </div>
    {/each}
  </div>
{/if}

<style>
  .net {
    container-type: inline-size;
    display: grid;
    grid-template-columns: repeat(12, minmax(0, 1fr));
    width: 100%;
  }
  .net.brush {
    touch-action: none;
  }
  .net > * {
    position: relative;
    aspect-ratio: 1;
    display: grid;
    place-items: center;
    padding: 0;
    border: 1.5px solid var(--ground);
    border-radius: 18%;
    background: var(--color, #6f6a62);
    font-weight: 700;
    font-size: clamp(10px, 4cqw, 20px);
    line-height: 1;
  }
  button {
    cursor: pointer;
  }
  button[aria-disabled='true'] {
    cursor: default;
  }
  .marked::after {
    content: '';
    position: absolute;
    inset: -3px;
    border: 2px dashed var(--ink);
    border-radius: 22%;
  }
  .selected {
    z-index: 1;
    outline: 3px solid var(--ink);
    outline-offset: 1px;
  }
  button:focus-visible {
    z-index: 2;
    border-radius: 18%;
    outline: 3px solid var(--ink);
    box-shadow: 0 0 0 7px var(--ground);
  }
</style>
