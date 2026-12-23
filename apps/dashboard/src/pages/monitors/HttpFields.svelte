<script lang="ts">
  import SecretInput from "../../components/SecretInput.svelte";
  import type { HttpAuth, HttpCheck } from "../../lib/types";
  import { Field, Input, Select, Switch, TagInput } from "../../ui";
  import AssertionsEditor from "./AssertionsEditor.svelte";
  import Disclosure from "../../components/Disclosure.svelte";
  import HeadersEditor from "./HeadersEditor.svelte";

  interface Props {
    http: HttpCheck;
    errors: Record<string, string>;
    /** Prefix of this request in error keys, e.g. `steps.0.`. */
    prefix?: string;
  }
  let { http = $bindable(), errors, prefix = "" }: Props = $props();
  const methods = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"].map((m) => ({
    value: m,
    label: m,
  }));
  const auths: Record<HttpAuth["kind"], () => HttpAuth> = {
    none: () => ({ kind: "none" }),
    basic: () => ({ kind: "basic", username: "", password: "" }),
    bearer: () => ({ kind: "bearer", token: "" }),
    api_key: () => ({ kind: "api_key", header: "X-API-Key", value: "" }),
  };
  const requestSummary = $derived(
    [
      http.auth.kind !== "none" && "authentication",
      http.headers.length && `${http.headers.length} ${http.headers.length === 1 ? "header" : "headers"}`,
      http.body && "body",
    ]
      .filter(Boolean)
      .join(", "),
  );
</script>

<div class="url">
  <Field label="Method"><Select bind:value={http.method} options={methods} /></Field>
  <Field label="URL" error={errors[`${prefix}url`]}>
    <SecretInput bind:value={http.url} type="url" placeholder="https://example.com/health" />
  </Field>
</div>

<Field label="Conditions" group help="All of them must hold, in addition to the status code.">
  <AssertionsEditor bind:assertions={http.assertions} />
</Field>

<Disclosure label="Authentication, headers and body" hint={requestSummary} open={Boolean(requestSummary)}>
  <Field label="Authentication">
    <Select
      value={http.auth.kind}
      options={[
        { value: "none", label: "None" },
        { value: "basic", label: "User name and password" },
        { value: "bearer", label: "Bearer token" },
        { value: "api_key", label: "Key in a header" },
      ]}
      onchange={(kind) => (http.auth = auths[kind]())}
    />
  </Field>
  {#if http.auth.kind === "basic"}
    <div class="form-grid">
      <Field label="User name"><Input bind:value={http.auth.username} autocomplete="off" /></Field>
      <Field label="Password"><SecretInput sensitive bind:value={http.auth.password} /></Field>
    </div>
  {:else if http.auth.kind === "bearer"}
    <Field label="Token"><SecretInput sensitive bind:value={http.auth.token} /></Field>
  {:else if http.auth.kind === "api_key"}
    <div class="form-grid">
      <Field label="Header"><Input bind:value={http.auth.header} mono /></Field>
      <Field label="Key"><SecretInput sensitive bind:value={http.auth.value} /></Field>
    </div>
  {/if}
  <Field label="Headers" group><HeadersEditor bind:headers={http.headers} /></Field>
  {#if !["GET", "HEAD"].includes(http.method) || http.body}
    <Field label="Body" optional>
      <SecretInput
        multiline
        bind:value={() => http.body ?? "", (v) => (http.body = v || null)}
        placeholder={'{ "ping": true }'}
      />
    </Field>
  {/if}
</Disclosure>

<Disclosure label="Response and TLS details">
  <Field
    label="Accepted status codes"
    help="Single codes or ranges, such as 200-299 or 401."
    error={errors[`${prefix}expected_status`]}
  >
    <TagInput bind:values={http.expected_status} mono placeholder="200-299" />
  </Field>
  <Switch label="Follow redirects" bind:checked={http.follow_redirects} />
  {#if http.follow_redirects}
    <div class="form-grid">
      <Field label="Most redirects">
        <Input
          type="number"
          min="1"
          max="20"
          bind:value={() => http.max_redirects, (v) => (http.max_redirects = Number(v))}
        />
      </Field>
      <Field label="Final URL starts with" optional>
        <Input
          bind:value={() => http.expect_final_url ?? "", (v) => (http.expect_final_url = String(v) || null)}
          mono
        />
      </Field>
    </div>
  {/if}
  <Switch
    label="Verify the certificate"
    help="Turn this off only for self-signed certificates in your own network."
    bind:checked={http.verify_tls}
  />
  <Field label="Warn before the certificate expires" help="Leave empty to ignore the expiry date.">
    <Input
      type="number"
      min="0"
      suffix="days"
      bind:value={() => http.cert_warn_days, (v) => (http.cert_warn_days = v === null ? null : Number(v))}
    />
  </Field>
</Disclosure>

<style>
  .url {
    display: grid;
    grid-template-columns: 116px minmax(0, 1fr);
    gap: var(--sp-2);
  }
</style>
