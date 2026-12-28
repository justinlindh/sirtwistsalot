<script lang="ts">
  import { pretty } from '../cube/notation.ts';

  interface Props {
    steps: readonly (readonly string[])[];
    /** Steps finished. The next one is marked as current while `active`. */
    done?: number;
    active?: boolean;
    label?: string;
  }
  let { steps, done = 0, active = false, label = 'Turns' }: Props = $props();
</script>

<ol aria-label={label}>
  {#each steps as step, i (i)}
    <li class={{ done: i < done, current: active && i === done }} aria-current={active && i === done ? 'step' : undefined}>
      {step.map(pretty).join(' ')}
    </li>
  {/each}
</ol>

<style>
  ol {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 2px;
    font-size: 1.15rem;
    font-weight: 600;
    font-variation-settings: 'wdth' 108;
    line-height: 1.3;
  }
  li {
    min-width: 2.1em;
    padding: 2px 5px;
    border-radius: 4px;
    text-align: center;
  }
  .done {
    color: #958d81;
  }
  .current {
    background: var(--accent);
    color: var(--on-accent);
  }
</style>
