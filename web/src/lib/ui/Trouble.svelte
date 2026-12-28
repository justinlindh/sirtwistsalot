<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { Problem } from '../api/Problem';

  interface Props {
    problem: Problem;
    /** `wrong` for something that went wrong, `note` for something to know. */
    tone?: 'wrong' | 'note';
    title?: string;
    ondismiss?: () => void;
    children?: Snippet;
  }
  let { problem, tone = 'wrong', title, ondismiss, children }: Props = $props();
</script>

<div class="trouble {tone}">
  <div>
    {#if title}<p class="title">{title}</p>{/if}
    <p class="message">{problem.message}</p>
    {#if problem.fix}<p>{problem.fix}</p>{/if}
    {@render children?.()}
  </div>
  {#if ondismiss}<button class="button small" onclick={ondismiss}>Dismiss</button>{/if}
</div>

<style>
  .trouble {
    display: flex;
    align-items: start;
    justify-content: space-between;
    gap: 16px;
    padding: 2px 0 2px 14px;
    border-left: 4px solid var(--ring-red);
  }
  .note {
    border-color: var(--edge);
  }
  .title {
    font-weight: 700;
  }
  .message {
    font-weight: 600;
  }
  .title + .message {
    font-weight: 400;
  }
  p + p {
    color: var(--muted);
  }
  .title + .message {
    color: var(--ink);
  }
</style>
