<script lang="ts">
  import type { Parsed } from '../cube/notation.ts';

  interface Props {
    value: string;
    parsed: Parsed;
    label: string;
    /** For turns as a person makes them. Small letters matter there, and a middle turn counts as one. */
    byHand?: boolean;
  }
  let { value = $bindable(), parsed, label, byHand = false }: Props = $props();
  const id = $props.id();
  const mistake = $derived(parsed.ok ? null : parsed.mistake);
  let under = $state<HTMLElement>();
</script>

<div class="field">
  <label for={id}>{label}</label>
  <div class="box">
    <!-- The same text underneath carries the mark, since a text box can't style a part of itself. -->
    <div class="under" aria-hidden="true" bind:this={under}>{#if mistake}{value.slice(0, mistake.at)}<mark>{value.slice(mistake.at, mistake.at + mistake.length)}</mark>{/if}</div>
    <textarea
      {id}
      rows="3"
      bind:value
      placeholder="R U2 F' L D' B2"
      autocapitalize={byHand ? 'off' : 'characters'}
      autocomplete="off"
      autocorrect="off"
      spellcheck="false"
      aria-invalid={mistake !== null}
      aria-describedby="{id}-said"
      onscroll={(e) => under && (under.scrollTop = e.currentTarget.scrollTop)}
    ></textarea>
  </div>
  <p id="{id}-said" class={['said', { wrong: mistake }]} aria-live="polite">
    {#if mistake}
      <span class="number">Place {mistake.at + 1}:</span> {mistake.message}
    {:else if parsed.ok && parsed.turns.length > 0 && !byHand}
      {parsed.turns.length} {parsed.turns.length === 1 ? 'turn' : 'turns'}
    {:else}
      Wide turns, slices, rotations and brackets like (R U R′ U′)3 work too.
    {/if}
  </p>
</div>

<style>
  label {
    display: block;
    margin-bottom: 6px;
    font-weight: 600;
  }
  .box {
    position: relative;
    display: grid;
    border-radius: var(--radius);
    background: var(--base);
  }
  .under,
  textarea {
    grid-area: 1 / 1;
    width: 100%;
    min-height: 104px;
    padding: 12px 14px;
    border: 1px solid transparent;
    font: 600 1.25rem/1.45 'Archivo Variable', sans-serif;
    font-variation-settings: 'wdth' 108;
    letter-spacing: 0.01em;
    white-space: pre-wrap;
    overflow-wrap: break-word;
  }
  .under {
    overflow: hidden;
    color: transparent;
  }
  textarea {
    display: block;
    background: transparent;
    border-color: var(--edge);
    resize: vertical;
  }
  textarea[aria-invalid='true'] {
    border-color: var(--ring-red);
  }
  mark {
    border-radius: 2px;
    background: #7c241d;
    box-shadow: 0 0 0 2px #7c241d;
    color: transparent;
  }
  .said {
    margin-top: 6px;
    color: var(--muted);
  }
  .wrong {
    color: var(--ink);
    font-weight: 600;
  }
</style>
