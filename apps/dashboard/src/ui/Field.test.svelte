<script lang="ts">
  import Field from "./Field.svelte";
  import Input from "./Input.svelte";

  interface Props {
    label: string;
    help?: string;
    error?: string;
    optional?: boolean;
    type?: "text" | "number";
    onvalue?: (value: unknown) => void;
  }
  let { type = "text", onvalue, ...field }: Props = $props();
  let value = $state<string | number | null>("");
</script>

<Field {...field}>
  <Input {type} bind:value={() => value, (next) => ((value = next), onvalue?.(next))} />
</Field>
