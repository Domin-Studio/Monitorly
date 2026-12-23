<script lang="ts">
  import type { Snippet } from "svelte";
  import { route } from "../lib/location.svelte";
  import { session } from "../lib/session.svelte";
  import { theme } from "../lib/theme.svelte";
  import { Icon, IconButton, Menu, type IconName, type MenuItem } from "../ui";
  import CommandPalette from "./CommandPalette.svelte";
  import Logo from "./Logo.svelte";
  import { openPalette } from "./palette.svelte";
  import { statusSummary } from "./summary.svelte";

  interface Props {
    section: string;
    loading?: boolean;
    children: Snippet;
  }
  let { section, loading = false, children }: Props = $props();
  let open = $state(false);
  let drawer = $state<HTMLDialogElement>();

  const nav: { id: string; label: string; icon: IconName; href: string }[] = [
    { id: "overview", label: "Overview", icon: "overview", href: "/" },
    { id: "monitors", label: "Monitors", icon: "monitor", href: "/monitors" },
    { id: "status-pages", label: "Status pages", icon: "page", href: "/status-pages" },
    { id: "heartbeats", label: "Heartbeats", icon: "heartbeat", href: "/heartbeats" },
    { id: "agents", label: "Agents", icon: "server", href: "/agents" },
    { id: "providers", label: "Providers", icon: "cloud", href: "/providers" },
    { id: "incidents", label: "Incidents", icon: "incident", href: "/incidents" },
    { id: "notifications", label: "Notifications", icon: "bell", href: "/notifications" },
    { id: "plugins", label: "Plugins", icon: "plugin", href: "/plugins" },
    { id: "analytics", label: "Analytics", icon: "chart", href: "/analytics" },
    { id: "settings", label: "Settings", icon: "settings", href: "/settings" },
  ];
  const summary = statusSummary();
  const counts = $derived<Record<string, { value: number; text: string } | undefined>>({
    monitors: summary.down ? { value: summary.down, text: `${summary.down} down` } : undefined,
    incidents: summary.incidents
      ? { value: summary.incidents, text: `${summary.incidents} open` }
      : undefined,
  });

  $effect(() => {
    void route.pathname;
    open = false;
  });
  $effect(() => {
    if (open && !drawer?.open) drawer?.showModal();
    else if (!open && drawer?.open) drawer.close();
  });

  const orgItems = $derived<MenuItem[]>(
    session.organisations.map((org) => ({
      label: org.name,
      checked: org.id === session.orgId,
      onselect: () => session.select(org.id),
    })),
  );
  const userItems = $derived<MenuItem[]>([
    { label: "Profile", icon: "user" as const, href: "/settings/profile" },
    { label: "Security", icon: "shield" as const, href: "/settings/security" },
    "separator" as const,
    ...(["light", "dark", "system"] as const).map((choice) => ({
      label: `${choice[0].toUpperCase()}${choice.slice(1)} theme`,
      icon: ({ light: "sun", dark: "moon", system: "system" } as const)[choice],
      checked: theme.choice === choice,
      onselect: () => theme.set(choice),
    })),
    "separator" as const,
    { label: "Sign out", icon: "logout" as const, onselect: () => void session.logout() },
  ]);
</script>

{#snippet navigation()}
  <div class="brand">
    <a href="/" aria-label="Monitorly, overview"><Logo height={20} /></a>
  </div>
  {#if session.organisations.length > 1}
    <div class="org">
      <Menu items={orgItems} label="Switch organisation" placement="bottom-start">
        {#snippet trigger(props)}
          <button type="button" class="org-button" {...props}>
            <span class="truncate">{session.org?.name}</span><Icon name="chevrons-up-down" />
          </button>
        {/snippet}
      </Menu>
    </div>
  {/if}
  <button type="button" class="search" onclick={() => openPalette()}>
    <Icon name="search" /><span class="grow">Search</span><kbd>Ctrl K</kbd>
  </button>
  <nav aria-label="Main">
    <ul>
      {#each nav as item (item.id)}
        <li>
          <a href={item.href} aria-current={section === item.id ? "page" : undefined}>
            <Icon name={item.icon} />
            <span class="grow">{item.label}</span>
            {#if counts[item.id]}
              <span class="count num" aria-label={counts[item.id]?.text}>{counts[item.id]?.value}</span>
            {/if}
          </a>
        </li>
      {/each}
    </ul>
  </nav>
  <div class="foot">
    <Menu items={userItems} label="Account" placement="bottom-start">
      {#snippet trigger(props)}
        <button type="button" class="user" {...props}>
          <span class="names">
            <span class="truncate">{session.user?.name}</span>
            <span class="truncate faint small">{session.org?.name}</span>
          </span>
          <Icon name="chevrons-up-down" />
        </button>
      {/snippet}
    </Menu>
  </div>
{/snippet}

<a class="skip" href="#content">Skip to content</a>
<div class="shell">
  <aside class="side">{@render navigation()}</aside>
  <header class="bar">
    <IconButton icon="menu" label="Open navigation" onclick={() => (open = true)} />
    <a href="/" aria-label="Monitorly, overview"><Logo height={18} /></a>
    <span class="grow"></span>
    <IconButton icon="search" label="Search" onclick={() => openPalette()} />
  </header>
  <!-- The dialog brings focus trapping and Escape; the panel is the same navigation. -->
  <dialog
    bind:this={drawer}
    aria-label="Navigation"
    onclose={() => (open = false)}
    onclick={(event) => {
      if (event.target === drawer) open = false;
    }}
  >
    {#if open}<div class="side in-drawer">{@render navigation()}</div>{/if}
  </dialog>
  <main id="content" tabindex="-1">
    {#if loading}<div class="progress" role="status"><span class="sr-only">Loading page</span></div>{/if}
    {#if !session.connected}
      <p class="offline" role="status">Live updates are interrupted. Reconnecting.</p>
    {/if}
    <div class="page">{@render children()}</div>
  </main>
</div>
<CommandPalette />

<style>
  .shell {
    display: grid;
    grid-template-columns: 228px minmax(0, 1fr);
    min-height: 100dvh;
  }
  .side {
    position: sticky;
    top: 0;
    display: flex;
    flex-direction: column;
    height: 100dvh;
    padding: 0 10px;
    background: var(--bg);
    border-right: 1px solid var(--border);
    overflow-y: auto;
  }
  .brand {
    display: flex;
    align-items: center;
    min-height: 60px;
    padding: 0 10px;
  }
  .org :global(.anchor) {
    width: 100%;
  }
  .org-button,
  .user,
  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-width: 0;
    height: var(--control-h);
    padding: 0 10px;
    border: 1px solid transparent;
    border-radius: var(--radius);
    background: none;
    text-align: left;
    cursor: pointer;
  }
  .org-button {
    justify-content: space-between;
    margin-bottom: 6px;
    font-weight: 550;
  }
  .org-button:hover,
  .user:hover {
    background: var(--surface-hover);
  }
  .org-button :global(svg),
  .user :global(svg) {
    color: var(--text-3);
  }
  .search {
    flex: none;
    margin-bottom: var(--sp-3);
    border-color: var(--border);
    background: var(--surface);
    color: var(--text-2);
  }
  .search:hover {
    border-color: var(--border-strong);
  }
  kbd {
    font-family: var(--font);
    font-size: var(--fs-xs);
    color: var(--text-3);
  }
  nav {
    flex: 1;
  }
  nav a {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 32px;
    margin-bottom: 1px;
    padding: 0 10px;
    border-radius: var(--radius);
    color: var(--text-2);
    font-weight: 500;
    text-decoration: none;
  }
  nav a:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  nav a[aria-current] {
    background: var(--surface-hover);
    color: var(--text);
    font-weight: 600;
  }
  nav a[aria-current] :global(svg) {
    color: var(--accent-text);
  }
  .count {
    min-width: 20px;
    padding: 0 6px;
    border-radius: 10px;
    background: var(--down-soft);
    color: var(--down-text);
    font-size: var(--fs-xs);
    font-weight: 600;
    line-height: 18px;
    text-align: center;
  }
  .foot {
    position: sticky;
    bottom: 0;
    padding: 8px 0 10px;
    background: var(--bg);
  }
  .foot :global(.anchor) {
    width: 100%;
  }
  .user {
    height: 46px;
    justify-content: space-between;
  }
  .names {
    display: grid;
    min-width: 0;
    line-height: 1.35;
    font-weight: 500;
  }
  .names .small {
    font-weight: 400;
  }
  .bar {
    display: none;
  }
  main {
    position: relative;
    min-width: 0;
    outline: none;
  }
  .page {
    max-width: 1320px;
    padding: 14px var(--sp-6) var(--sp-7);
  }
  .offline {
    padding: 6px var(--sp-6);
    background: var(--degraded-soft);
    font-size: var(--fs-sm);
  }
  .progress {
    position: fixed;
    inset: 0 0 auto;
    z-index: 20;
    height: 2px;
    overflow: hidden;
  }
  .progress::before {
    content: "";
    position: absolute;
    inset: 0;
    background: var(--accent);
    transform-origin: left;
    animation: load 4s cubic-bezier(0.1, 0.7, 0.2, 1) forwards;
  }
  @keyframes load {
    from {
      transform: scaleX(0.05);
    }
    to {
      transform: scaleX(0.9);
    }
  }
  .skip {
    position: fixed;
    top: -60px;
    left: 12px;
    z-index: 30;
    padding: 8px 12px;
    border-radius: var(--radius);
    background: var(--accent);
    color: var(--on-accent);
  }
  .skip:focus {
    top: 12px;
  }
  dialog {
    width: 280px;
    max-width: 84vw;
    height: 100dvh;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    background: var(--bg);
  }
  dialog::backdrop {
    background: rgb(10 13 20 / 0.45);
  }
  .in-drawer nav a {
    height: 42px;
  }
  @media (max-width: 960px) {
    .shell {
      display: block;
    }
    aside.side {
      display: none;
    }
    .bar {
      position: sticky;
      top: 0;
      z-index: 10;
      display: flex;
      align-items: center;
      gap: var(--sp-2);
      height: 52px;
      padding: 0 8px;
      background: var(--surface);
      border-bottom: 1px solid var(--border);
    }
    .page {
      padding: var(--sp-4) var(--sp-4) var(--sp-7);
    }
    .offline {
      padding-inline: var(--sp-4);
    }
  }
  @media (min-width: 761px) and (max-width: 960px) {
    .page {
      padding-inline: var(--sp-5);
    }
  }
</style>
