<script lang="ts">
  interface Props {
    text: string;
    onundo: () => void;
  }
  let { text, onundo }: Props = $props();
</script>

<div class="undo" role="status">
  <span>{text}</span>
  <button class="button" onclick={onundo}>Undo</button>
</div>

<style>
  span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .button {
    flex: none;
  }
  .undo {
    position: fixed;
    right: 16px;
    bottom: 24px;
    left: 16px;
    z-index: 9;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    max-width: 420px;
    margin: 0 auto;
    padding: 6px 6px 6px 18px;
    border-radius: 10px;
    background: var(--ink);
    color: var(--base);
  }
  .button {
    border-color: var(--base);
  }
  .button:hover {
    color: var(--ink);
  }
  @media (max-width: 860px) {
    .undo {
      bottom: calc(84px + env(safe-area-inset-bottom));
    }
  }
</style>
