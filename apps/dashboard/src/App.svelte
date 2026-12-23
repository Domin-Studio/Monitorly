<script lang="ts">
  import { onMount } from "svelte";
  import { api, isApiError } from "./lib/api";
  import { live } from "./lib/live";
  import { go, route } from "./lib/location.svelte";
  import { createMatcher, isInternalClick, type Params, type Route } from "./lib/router";
  import { session } from "./lib/session.svelte";
  import { theme } from "./lib/theme.svelte";
  import type { Organisation, SetupState } from "./lib/types";
  import NoOrganisation from "./components/NoOrganisation.svelte";
  import Shell from "./components/Shell.svelte";
  import { routes } from "./routes";
  import { Button, ConfirmHost, EmptyState, Toaster } from "./ui";

  const match = createMatcher(routes);
  let failure = $state<Error>();
  let ready = $state(false);
  let view = $state.raw<{
    Page: Awaited<ReturnType<Route["load"]>>["default"];
    route: Route;
    params: Params;
    key: string;
  }>();
  let missing = $state(false);
  let slow = $state(false);

  /** Undefined once setup is complete: the route disappears with it. */
  const setupState = () =>
    api.get<SetupState>("/setup").catch((error) => {
      if (isApiError(error) && error.status === 404) return undefined;
      throw error;
    });

  async function boot() {
    failure = undefined;
    try {
      let setup: SetupState | undefined;
      const signedIn = await session.load().catch(async (error) => {
        // Before the first administrator exists, the server answers nothing but the wizard.
        if (isApiError(error) && error.status === 503) setup = await setupState().catch(() => undefined);
        if (!setup?.needed) throw error;
        return false;
      });
      const found = match(route.pathname);
      if (!signedIn && found?.route.layout !== "public") {
        setup ??= await setupState();
        const next = route.pathname + route.search;
        await go(
          setup?.needed ? "/setup" : next === "/" ? "/login" : `/login?next=${encodeURIComponent(next)}`,
          {
            replace: true,
          },
        );
      }
      ready = true;
    } catch (error) {
      failure = error as Error;
    }
  }

  onMount(() => {
    void boot();
    const online = () => live.wake();
    // Another administrator changed the settings, for example the default colours.
    const off = live.onMessage((message) => {
      if (message.type !== "changed" || message.collection !== "organisation" || !session.orgId) return;
      void api.get<Organisation>(session.base).then(
        (org) => session.updateOrg(org),
        () => {},
      );
    });
    addEventListener("online", online);
    return () => {
      off();
      removeEventListener("online", online);
    };
  });

  $effect(() => {
    if (!ready) return;
    const org = session.org;
    if (org) void theme.follow(`/orgs/${org.id}`, org.settings.dashboard_theme ?? "");
  });

  $effect(() => {
    if (!ready) return;
    const path = route.pathname;
    const found = match(path);
    missing = !found;
    if (!found) return;
    let current = true;
    const timer = setTimeout(() => (slow = true), 300);
    found.route
      .load()
      .then(
        ({ default: Page }) => {
          if (!current) return;
          failure = undefined;
          // A route with other parameters is a new page, not an update of the old one.
          view = { Page, route: found.route, params: found.params, key: path };
        },
        () => {
          if (!current) return;
          // Chunks of an older version are gone after an update of the server.
          failure = new Error(
            "This page could not be loaded. The server may have been updated; reload to continue.",
          );
        },
      )
      .finally(() => {
        clearTimeout(timer);
        slow = false;
      });
    return () => {
      current = false;
      clearTimeout(timer);
    };
  });

  function click(event: MouseEvent) {
    const link = (event.target as Element | null)?.closest?.("a");
    if (!link || !isInternalClick(event, link)) return;
    event.preventDefault();
    void go(link.pathname + link.search + link.hash);
  }
  const layout = $derived(view?.route.layout ?? "app");
</script>

<svelte:document onclick={click} />

{#snippet problem(error: Error)}
  <div role="alert">
    <EmptyState title="Something went wrong" text={error.message}>
      <Button icon="refresh" onclick={() => location.reload()}>Reload</Button>
    </EmptyState>
  </div>
{/snippet}

{#snippet page()}
  {#if view}
    <!-- Pages of the application belong to an organisation; signing in must not restart the others. -->
    {#key view.route.layout === "public" ? view.key : `${view.key}|${session.orgId}`}
      <svelte:boundary onerror={(error) => console.error(error)}>
        <view.Page {...view.params} />
        {#snippet failed(error)}{@render problem(error as Error)}{/snippet}
      </svelte:boundary>
    {/key}
  {/if}
{/snippet}

{#if failure && !session.user}
  <main class="alone">{@render problem(failure)}</main>
{:else if ready && missing && !session.user}
  <main class="alone">
    <EmptyState title="Page not found"><Button href="/">Go to the dashboard</Button></EmptyState>
  </main>
{:else if ready && (view || missing)}
  {#if layout !== "app" && !missing}
    {@render page()}
  {:else if session.user && !session.org}
    <NoOrganisation />
  {:else if session.user}
    <Shell loading={slow} section={view?.route.section ?? route.pathname.split("/")[1]}>
      {#if failure}{@render problem(failure)}
      {:else if missing}
        <EmptyState title="Page not found" text="The address may be mistyped, or the page has moved.">
          <Button href="/">Go to the overview</Button>
        </EmptyState>
      {:else}{@render page()}{/if}
    </Shell>
  {/if}
{/if}
<Toaster />
<ConfirmHost />

<style>
  .alone {
    max-width: 480px;
    margin: 12vh auto;
    padding: 0 var(--sp-4);
  }
</style>
