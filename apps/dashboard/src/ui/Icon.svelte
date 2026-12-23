<script lang="ts">
  import { icons, type IconName } from "./icons";

  interface Props {
    name: IconName;
    size?: 16 | 20;
    /** Accessible name; decorative when left out. */
    label?: string;
  }
  let { name, size = 16, label }: Props = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 16 16"
  fill="none"
  stroke="currentColor"
  stroke-width={size === 20 ? 1.3 : 1.5}
  stroke-linecap="round"
  stroke-linejoin="round"
  role={label ? "img" : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : "true"}
>
  <path d={icons[name]} />
</svg>

<style>
  svg {
    flex: none;
    display: block;
  }
</style>
