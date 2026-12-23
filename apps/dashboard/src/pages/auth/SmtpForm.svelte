<script lang="ts" module>
  import type { Smtp } from "../../lib/types";
  export const emptySmtp = (): Smtp => ({
    host: "",
    port: 587,
    encryption: "starttls",
    username: "",
    password: "",
    from: "",
  });
</script>

<script lang="ts">
  import { Field, Input, Select } from "../../ui";

  interface Props {
    smtp: Smtp;
    errors?: Record<string, string>;
  }
  let { smtp = $bindable(), errors = {} }: Props = $props();
  const ports = { tls: 465, starttls: 587, none: 25 };
</script>

<div class="form-grid">
  <Field label="Host" error={errors["smtp.host"]}>
    <Input bind:value={smtp.host} placeholder="smtp.example.com" autocomplete="off" />
  </Field>
  <Field label="Encryption">
    <Select
      bind:value={smtp.encryption}
      options={[
        { value: "starttls", label: "STARTTLS" },
        { value: "tls", label: "TLS" },
        { value: "none", label: "None" },
      ]}
      onchange={(next) => {
        if (Object.values(ports).includes(smtp.port)) smtp.port = ports[next];
      }}
    />
  </Field>
  <Field label="Port" error={errors["smtp.port"]}>
    <Input type="number" min="1" max="65535" bind:value={() => smtp.port, (v) => (smtp.port = Number(v))} />
  </Field>
  <Field label="User name" optional>
    <Input bind:value={smtp.username} autocomplete="off" />
  </Field>
  <Field label="Password" optional>
    <Input type="password" bind:value={smtp.password} autocomplete="new-password" />
  </Field>
  <Field label="Sender" error={errors["smtp.from"]}>
    <Input bind:value={smtp.from} placeholder="Monitorly <alerts@example.com>" autocomplete="off" />
  </Field>
</div>
