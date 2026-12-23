<script lang="ts">
  import type { JsonObject, JsonSchema } from "../lib/types";
  import SchemaForm from "./SchemaForm.svelte";

  interface Props {
    schema: JsonSchema;
    errors?: Record<string, string>;
    onvalue: (value: JsonObject) => void;
  }
  let { schema, errors, onvalue }: Props = $props();
  let value = $state<JsonObject>({});
  $effect(() => onvalue($state.snapshot(value)));
</script>

<SchemaForm {schema} {errors} bind:value />
