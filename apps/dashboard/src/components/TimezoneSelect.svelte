<script lang="ts">
  import { timezone, timezones } from "../lib/format";
  import { Select } from "../ui";

  interface Props {
    value?: string | null;
    /** Label of an empty choice, e.g. "Same as this browser". */
    emptyLabel?: string;
    disabled?: boolean;
    label?: string;
  }
  let { value = $bindable(), emptyLabel, disabled = false, label }: Props = $props();
  const names = timezones();
  const options = $derived([
    ...(emptyLabel ? [{ value: "", label: emptyLabel }] : []),
    // Keeps zones that this browser does not know.
    ...[...new Set([timezone(), ...(value ? [value] : []), ...names])].map((name) => ({
      value: name,
      label: name.replaceAll("_", " "),
    })),
  ]);
</script>

<Select value={value ?? ""} onchange={(next) => (value = next)} {options} {disabled} aria-label={label} />
