<script lang="ts">
  interface Props {
    /** Signed change against the period before; null when there is nothing to compare. */
    value: number | null;
    format: (value: number) => string;
    /** Whether a rise is an improvement. */
    good: "up" | "down";
    words?: [string, string];
  }
  let { value, format, good, words = ["higher", "lower"] }: Props = $props();
  const text = $derived(
    value === null
      ? "no earlier data"
      : value === 0
        ? "unchanged"
        : `${format(Math.abs(value))} ${words[value > 0 ? 0 : 1]} than before`,
  );
  const better = $derived(value ? value > 0 === (good === "up") : null);
</script>

<dd class={["small", better === null ? "muted" : better ? "better" : "worse"]}>{text}</dd>

<style>
  .better {
    color: var(--up-text);
  }
  .worse {
    color: var(--down-text);
  }
</style>
