<script lang="ts" generics="T extends string">
  interface Props {
    label: string;
    options: readonly { value: T; label: string }[];
    value: T;
    onchange?: (value: T) => void;
    hideLabel?: boolean;
  }
  let { label, options, value = $bindable(), onchange, hideLabel = false }: Props = $props();
  const id = $props.id();
</script>

<fieldset>
  <legend class={{ sr: hideLabel }}>{label}</legend>
  <div class="options">
    {#each options as o (o.value)}
      <label class={{ on: o.value === value }}>
        <input
          class="sr"
          type="radio"
          name={id}
          value={o.value}
          checked={o.value === value}
          onchange={() => {
            value = o.value;
            onchange?.(o.value);
          }}
        />
        {o.label}
      </label>
    {/each}
  </div>
</fieldset>

<style>
  legend {
    padding: 0;
    margin-bottom: 6px;
    color: var(--muted);
    font-size: 0.9rem;
  }
  .options {
    display: inline-flex;
    flex-wrap: wrap;
    max-width: 100%;
    padding: 3px;
    gap: 2px;
    border-radius: 8px;
    background: var(--base);
  }
  label {
    position: relative;
    display: flex;
    align-items: center;
    min-height: 40px;
    padding: 4px 14px;
    border-radius: 6px;
    font-weight: 600;
    color: var(--muted);
    cursor: pointer;
  }
  label:hover {
    color: var(--ink);
  }
  .on {
    background: var(--pressed);
    color: var(--ink);
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  @media (max-width: 480px) {
    label {
      padding-inline: 11px;
    }
  }
  label:has(:focus-visible) {
    outline: 3px solid var(--ink);
    outline-offset: 1px;
  }
</style>
