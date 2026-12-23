<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import Section from "../../components/Section.svelte";
  import DurationInput from "../../components/DurationInput.svelte";
  import { api } from "../../lib/api";
  import { Form } from "../../lib/form.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import type { InstanceSettings } from "../../lib/types";
  import { Button, Field, Input, Select, Switch, TagInput, Textarea, toast } from "../../ui";

  let draft = $state<Omit<InstanceSettings, "smtp">>();
  const source = new Resource(async (signal) => {
    const { smtp: _, ...rest } = await api.get<InstanceSettings>("/admin/settings", undefined, { signal });
    draft = structuredClone(rest);
    return rest;
  });
  const form = new Form();
  async function save() {
    const d = draft;
    if (!d) return;
    const done = await form.submit(
      () =>
        api.patch("/admin/settings", {
          ...$state.snapshot(d),
          trusted_plugin_keys: d.trusted_plugin_keys.map((k) => k.trim()).filter(Boolean),
        }),
      {
        public_url: /^https?:\/\/\S+$/.test(d.public_url)
          ? undefined
          : "Enter an address that starts with https:// or http://.",
      },
    );
    if (done) toast.success("Instance settings saved.");
  }
</script>

<Loadable {source} what="the instance settings">
  {#snippet children(_)}
    {#if draft}
      <form novalidate onsubmit={(event) => (event.preventDefault(), void save())}>
        <Section split title="Access" description="Applies to every organisation on this server.">
          <div class="stack">
            <Field
              label="Public address"
              help="Used for links in emails, heartbeats and webhooks."
              error={form.errors.public_url}
            >
              <Input type="url" bind:value={draft.public_url} mono />
            </Field>
            <Field label="Who can create an account" error={form.errors.registration}>
              <Select
                bind:value={draft.registration}
                options={[
                  { value: "closed", label: "Nobody" },
                  { value: "invite", label: "People with an invitation" },
                  { value: "open", label: "Anyone" },
                ]}
              />
            </Field>
            <Switch
              label="New accounts must confirm their email address"
              bind:checked={draft.require_email_verification}
            />
          </div>
        </Section>
        <Section
          split
          title="Network"
          description="Protects services next to this server from being probed through monitors."
        >
          <div class="stack">
            <Switch
              label="Allow checks of private addresses"
              help="Needed to monitor services in your own network from this server. An administrator of an organisation then allows it for each monitor."
              bind:checked={draft.allow_private_targets}
            />
            {#if !draft.allow_private_targets}
              <Field
                label="Except these networks"
                optional
                help="Private networks that may be checked, for example 10.0.8.0/24."
                error={form.errors.allowed_networks}
              >
                <TagInput mono bind:values={draft.allowed_networks} placeholder="10.0.8.0/24" />
              </Field>
            {/if}
          </div>
        </Section>
        <Section split title="Providers and plugins">
          <div class="stack">
            <Field label="Read provider feeds every" error={form.errors.provider_poll_secs}>
              <DurationInput
                bind:value={
                  () => draft?.provider_poll_secs, (v) => draft && (draft.provider_poll_secs = v ?? 300)
                }
                units={["seconds", "minutes", "hours"]}
              />
            </Field>
            <Field
              label="Plugin marketplace"
              optional
              help="Address of the catalogue. Leave empty to turn the marketplace off."
              error={form.errors.marketplace_url}
            >
              <Input type="url" mono bind:value={draft.marketplace_url} />
            </Field>
            <Field
              label="Trusted plugin keys"
              optional
              help="One public key per line. Plugins signed with them count as verified."
              error={form.errors.trusted_plugin_keys}
            >
              <Textarea
                mono
                rows={3}
                bind:value={
                  () => draft?.trusted_plugin_keys.join("\n") ?? "",
                  (v) => draft && (draft.trusted_plugin_keys = v.split("\n"))
                }
              />
            </Field>
          </div>
        </Section>
        <div class="save">
          <Button type="submit" variant="primary" loading={form.busy}>Save instance settings</Button>
        </div>
      </form>
    {/if}
  {/snippet}
</Loadable>

<style>
  .save {
    padding-top: var(--sp-4);
    border-top: 1px solid var(--border);
  }
</style>
