<script lang="ts">
  import { CopyButton, Icon } from "../ui";

  interface Props {
    label: string;
    value: string;
  }
  let { label, value }: Props = $props();
</script>

<div class="secret">
  <div class="top">
    <span class="label">{label}</span>
    <CopyButton text={value} label="Copy" withText />
  </div>
  <code>{value}</code>
  <p><Icon name="info" />Store it now. It is not shown again.</p>
</div>

<style>
  .secret {
    display: grid;
    gap: 8px;
    padding: 12px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
  }
  .top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: var(--sp-2);
  }
  .label {
    font-weight: 550;
  }
  code {
    overflow-wrap: anywhere;
    font-size: var(--fs-sm);
    line-height: 1.6;
  }
  p {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--fs-sm);
    color: var(--text-2);
  }
</style>
