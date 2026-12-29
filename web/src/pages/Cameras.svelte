<script lang="ts">
  import type { CameraId } from '../lib/api/CameraId';
  import type { Face } from '../lib/api/Face';
  import type { State } from '../lib/api/State';
  import type { StickerReading } from '../lib/api/StickerReading';
  import { client } from '../lib/client.ts';
  import { COLOR_NAMES, COLORS, FACE_NAMES, LETTER_COLORS } from '../lib/cube/colors.ts';
  import { faceOf, FACES } from '../lib/cube/cube.ts';
  import { app, prefs } from '../lib/state/app.svelte.ts';
  import { whenInText } from '../lib/state/describe.ts';
  import CameraPicture, { type Source } from '../lib/ui/CameraPicture.svelte';
  import Choice from '../lib/ui/Choice.svelte';
  import LightsButton from '../lib/ui/LightsButton.svelte';
  import Net from '../lib/ui/Net.svelte';
  import Trouble from '../lib/ui/Trouble.svelte';

  let { state: machine }: { state: State } = $props();

  let source = $state<Source>('live');
  let show = $state({ regions: true, colors: false, confidence: false, hidden: false });
  let selected = $state<number | null>(null);
  let busy = $state(false);

  const reading = $derived(machine.reading);
  const least = $derived(Number(machine.settings.values['vision.min_confidence'] ?? 0));
  const letters = $derived(reading?.stickers.map((s) => s.color ?? '?').join('') ?? null);
  const doubtful = $derived(
    reading?.stickers.flatMap((s, i) => (s.color === null || (!s.corrected && s.confidence < least) ? [i] : [])) ?? [],
  );
  const chosen = $derived(selected === null ? undefined : reading?.stickers[selected]);
  const percent = (v: number) => `${Math.round(v * 100)}%`;
  const measured = (s: StickerReading) => `rgb(${s.rgb.map((v) => Math.round(v * 255)).join(' ')})`;
  const seen = (camera: CameraId) =>
    (reading?.stickers ?? []).flatMap((s, i) => (s.camera === camera && (show.hidden || !s.hidden || i === selected) ? [{ s, i }] : []));
  const middle = (s: StickerReading, axis: 0 | 1) => (s.outline.reduce((sum, p) => sum + p[axis], 0) / 4) * 100;

  const canRead = $derived(machine.run === null && !busy);
  async function read() {
    busy = true;
    await app.act(() => client.read());
    busy = false;
  }
  async function correct(color: Face) {
    if (selected === null || busy) return;
    busy = true;
    await app.act(() => client.correct([{ index: selected!, color }]));
    busy = false;
  }
</script>

{#snippet overlay(camera: CameraId)}
  {#if show.regions || selected !== null}
    <svg viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true">
      {#each seen(camera) as { s, i } (i)}
        {#if show.regions || i === selected}
          <polygon points={s.outline.map((p) => p.join()).join(' ')} class={{ hidden: s.hidden, selected: i === selected, doubt: doubtful.includes(i) }} />
        {/if}
      {/each}
    </svg>
  {/if}
  {#if show.colors || show.confidence}
    <div class="labels" aria-hidden="true">
      {#each seen(camera) as { s, i } (i)}
        <span style:left="{middle(s, 0)}%" style:top="{middle(s, 1)}%">
          {#if show.colors}<b>{s.color ?? '?'}</b>{/if}
          {#if show.confidence}<i class="number">{Math.round(s.confidence * 100)}</i>{/if}
        </span>
      {/each}
    </div>
  {/if}
{/snippet}

<div class="page">
  <div class="row between">
    <h1>Cameras</h1>
    <div class="row">
      <LightsButton on={machine.machine.lights_on} />
      <button class="button main" disabled={!canRead} aria-describedby="why-read" onclick={read}>Read now</button>
    </div>
  </div>
  {#if machine.run}<p id="why-read" class="muted">A run is using the cameras. Reading by hand works again when it ends.</p>{/if}

  <div class="layout">
    <section class="stack" aria-label="Pictures">
      <div class="controls">
        <Choice
          label="Picture"
          bind:value={source}
          options={[{ value: 'live', label: 'Live' }, { value: 'short', label: 'Short' }, { value: 'long', label: 'Long' }, { value: 'merged', label: 'Combined' }]}
        />
        <fieldset>
          <legend class="muted small-text">Show on top</legend>
          <div class="checks">
            <label class="check"><input type="checkbox" bind:checked={show.regions} />Regions</label>
            <label class="check"><input type="checkbox" bind:checked={show.colors} />Colors</label>
            <label class="check"><input type="checkbox" bind:checked={show.confidence} />Confidence</label>
            <label class="check"><input type="checkbox" bind:checked={show.hidden} />Hidden stickers</label>
          </div>
        </fieldset>
      </div>
      <div class="pictures">
        <CameraPicture camera="top" {source}>{@render overlay('top')}</CameraPicture>
        <CameraPicture camera="lower" {source}>{@render overlay('lower')}</CameraPicture>
      </div>
    </section>

    <section class="stack" aria-labelledby="stickers">
      <div class="row between">
        <h2 id="stickers">Detected stickers</h2>
        <label class="check"><input type="checkbox" checked={prefs.letters} onchange={(e) => prefs.setLetters(e.currentTarget.checked)} />Letters</label>
      </div>
      {#if reading}
        <Net cube={letters} label="Detected stickers" {selected} marked={doubtful} onpick={(i) => (selected = selected === i ? null : i)} />
        {#if reading.problem}
          <Trouble problem={reading.problem} />
        {/if}
        <p class="muted small-text">
          Read {whenInText(reading.at)}.
          {#if doubtful.length > 0}{doubtful.length === 1 ? 'One doubtful sticker is' : `${doubtful.length} doubtful stickers are`} marked with a dashed line.{/if}
        </p>
        {#if chosen && selected !== null}
          <div class="detail" aria-live="polite">
            <h3>{FACE_NAMES[faceOf(selected)]} {(selected % 9) + 1}: {chosen.color ? COLOR_NAMES[chosen.color].toLowerCase() : 'unknown'}</h3>
            <p>
              {#if chosen.corrected}
                Set by you.
              {:else}
                <span class="number">{percent(chosen.confidence)}</span> sure.
              {/if}
              {#if chosen.hidden}Behind a tip, so it was worked out from the rest of its corner.{/if}
            </p>
            <table>
              <caption class="sr">Distance from the measured color to each reference color</caption>
              <thead>
                <tr><th scope="col">Color</th><th scope="col">Distance</th></tr>
              </thead>
              <tbody>
                {#each FACES.map((f, i) => ({ f, d: chosen.distances[i]! })).sort((a, b) => a.d - b.d) as { f, d } (f)}
                  <tr>
                    <th scope="row"><span class="dot" style:background={COLORS[f]}></span>{COLOR_NAMES[f]}</th>
                    <td class="number">{d.toFixed(3)}</td>
                  </tr>
                {/each}
              </tbody>
              <tfoot>
                <tr><th scope="row"><span class="dot" style:background={measured(chosen)}></span>Measured</th><td class="number">{chosen.rgb.map((v) => v.toFixed(2)).join(' ')}</td></tr>
              </tfoot>
            </table>
            <fieldset>
              <legend>Correct it to</legend>
              <div class="colors">
                {#each FACES as f (f)}
                  <button
                    style:background={COLORS[f]}
                    style:color={LETTER_COLORS[f]}
                    aria-label={COLOR_NAMES[f]}
                    aria-pressed={chosen.color === f}
                    disabled={!canRead}
                    onclick={() => correct(f)}>{f}</button>
                {/each}
              </div>
              <p class="muted small-text">The next run can use the corrected reading.</p>
            </fieldset>
          </div>
        {:else}
          <p class="muted">Choose a sticker to see how it was read, or to correct it.</p>
        {/if}
      {:else}
        <Net cube={null} label="No stickers yet" />
        <p class="muted">Nothing has been read yet. <strong>Read now</strong> looks at the cube without moving it.</p>
      {/if}
    </section>
  </div>
  <p class="muted small-text">
    Setting the cameras up, or collecting pictures for the vision? There is a <a href="/bench">bench</a> for that.
  </p>
</div>

<style>
  .between {
    justify-content: space-between;
  }
  .layout {
    display: grid;
    grid-template-columns: minmax(0, 1.35fr) minmax(320px, 1fr);
    gap: 32px 56px;
  }
  .controls {
    display: flex;
    flex-wrap: wrap;
    gap: 14px 36px;
  }
  .checks {
    display: flex;
    flex-wrap: wrap;
    gap: 0 20px;
  }
  .pictures {
    display: grid;
    gap: 20px;
  }
  svg,
  .labels {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  polygon {
    fill: none;
    stroke: #fff;
    stroke-width: 1.5px;
    vector-effect: non-scaling-stroke;
  }
  polygon.hidden {
    stroke-dasharray: 5 4;
  }
  polygon.doubt {
    stroke-width: 3px;
    stroke-dasharray: 8 4;
  }
  polygon.selected {
    stroke: var(--accent);
    stroke-width: 4px;
    stroke-dasharray: none;
  }
  .labels span {
    position: absolute;
    translate: -50% -50%;
    display: flex;
    gap: 4px;
    padding: 1px 5px;
    border-radius: 3px;
    background: #100f0ecc;
    color: #fff;
    font-size: 0.75rem;
    line-height: 1.4;
  }
  .labels i {
    font-style: normal;
  }
  .detail {
    display: grid;
    gap: 14px;
    padding-top: 16px;
    border-top: 1px solid var(--line);
  }
  table {
    border-collapse: collapse;
    width: 100%;
    max-width: 340px;
  }
  thead th {
    color: var(--muted);
    font-size: 0.85rem;
  }
  th {
    padding: 3px 0;
    font-weight: 500;
    text-align: left;
  }
  td,
  th:last-child {
    text-align: right;
  }
  tfoot :is(th, td) {
    padding-top: 7px;
    border-top: 1px solid var(--line);
  }
  .dot {
    display: inline-block;
    width: 14px;
    height: 14px;
    margin-right: 10px;
    border-radius: 3px;
    vertical-align: -2px;
  }
  legend {
    margin-bottom: 8px;
    padding: 0;
    font-weight: 600;
  }
  legend.muted {
    font-weight: 400;
    margin-bottom: 4px;
  }
  .colors {
    display: flex;
    gap: 8px;
    margin-bottom: 10px;
  }
  .colors button {
    width: 46px;
    height: 46px;
    border: 0;
    border-radius: 9px;
    font-weight: 700;
    cursor: pointer;
  }
  .colors [aria-pressed='true'] {
    outline: 3px solid var(--ink);
    outline-offset: 2px;
  }
  .colors button:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  @media (min-width: 1900px) {
    .pictures {
      grid-template-columns: 1fr 1fr;
    }
  }
  @media (max-width: 980px) {
    .layout {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
