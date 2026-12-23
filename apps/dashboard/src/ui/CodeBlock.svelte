<script lang="ts">
  import CopyButton from "./CopyButton.svelte";

  interface Props {
    code: string;
    /** File name or language shown above the code. */
    title?: string;
    wrap?: boolean;
    maxHeight?: number;
    copyLabel?: string;
  }
  let { code, title, wrap = false, maxHeight, copyLabel = "Copy code" }: Props = $props();
  const lines = $derived(
    code.split("\n").map((text) => ({ text, comment: /^\s*(#(?!!)|\/\/|::|--\s)/.test(text) })),
  );
</script>

<div class={["block", title && "titled"]}>
  {#if title}<div class="title">{title}</div>{/if}
  <div class="copy"><CopyButton text={code} label={copyLabel} /></div>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <pre class={{ wrap }} style:max-height={maxHeight ? `${maxHeight}px` : undefined} tabindex="0"><code
      >{#each lines as line, i (i)}<span class={{ comment: line.comment }}>{line.text}</span>{i <
        lines.length - 1
          ? "\n"
          : ""}{/each}</code
    ></pre>
</div>

<style>
  .block {
    position: relative;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg);
    min-width: 0;
  }
  .title {
    display: flex;
    align-items: center;
    height: 36px;
    padding: 0 44px 0 12px;
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-sm);
    color: var(--text-2);
  }
  .copy {
    position: absolute;
    top: 4px;
    right: 4px;
    border-radius: var(--radius);
    background: var(--bg);
  }
  pre {
    margin: 0;
    padding: 10px 44px 10px 12px;
    overflow: auto;
    font-size: var(--fs-sm);
    line-height: 1.6;
    tab-size: 2;
  }
  .titled pre {
    padding-right: 12px;
  }
  .wrap {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  code {
    font-size: 1em;
  }
  .comment {
    color: var(--text-3);
  }
</style>
