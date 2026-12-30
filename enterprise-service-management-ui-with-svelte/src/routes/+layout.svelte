<script lang="ts">
  import "../app.css";
  import { enhance } from "$app/forms";
  import { page } from "$app/state";
  import { fromAction } from "svelte/attachments";
  import ThemePicker from "@lilydesignsystem/svelte-theme-picker";
  import TextSizePicker from "@lilydesignsystem/svelte-text-size-picker";
  import { SkipLink } from "@lilydesignsystem/svelte-headless";
  import type { Snippet } from "svelte";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import CommandPalette from "#lib/components/CommandPalette.svelte";
  import type { LayoutData } from "./$types";

  let { children, data }: { children: Snippet; data: LayoutData } = $props();

  let menuOpen = $state(false);
  let paletteOpen = $state(false);

  function onGlobalKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      menuOpen = false;
      paletteOpen = false;
    } else if (
      data.me &&
      (e.metaKey || e.ctrlKey) &&
      e.key.toLowerCase() === "k"
    ) {
      e.preventDefault();
      paletteOpen = !paletteOpen;
      menuOpen = false;
    }
  }

  const staff = $derived(
    !!data.me && (data.me.admin || data.me.departments.length > 0),
  );
  const links = $derived(
    data.me
      ? [
          { href: "/", label: "Service portal", show: true },
          { href: "/cases", label: "Cases", show: true },
          { href: "/tasks", label: "Tasks", show: true },
          { href: "/changes", label: "Change calendar", show: staff },
          { href: "/knowledge", label: "Knowledge", show: true },
          { href: "/insight", label: "Insight", show: staff },
          { href: "/documents", label: "Documents", show: staff },
          { href: "/admin", label: "Administration", show: data.me.admin },
          { href: "/audit", label: "Audit log", show: data.me.admin },
        ].filter((l) => l.show)
      : [],
  );
  const current = (href: string) =>
    href === "/"
      ? page.url.pathname === "/"
      : page.url.pathname === href || page.url.pathname.startsWith(`${href}/`);
  const title = $derived(
    page.error ? "Problem" : (page.data.title ?? "Service portal"),
  );
</script>

<svelte:head>
  <title>{title} - Enterprise Service Management</title>
</svelte:head>
<svelte:window onkeydown={onGlobalKey} />

<SkipLink href="#main-content" label="Skip to main content" />
<header class="topbar">
  <button
    type="button"
    class="hamburger"
    aria-label="Menu"
    aria-expanded={menuOpen}
    aria-controls="primary-nav"
    onclick={() => (menuOpen = !menuOpen)}
  >
    <span aria-hidden="true">&#9776;</span>
  </button>
  <a class="brand" href="/">Enterprise Service Management</a>
  <nav id="primary-nav" aria-label="Main" class={{ open: menuOpen }}>
    <ul>
      {#each links as link (link.href)}
        <li>
          <a
            href={link.href}
            aria-current={current(link.href) ? "page" : undefined}
            onclick={() => (menuOpen = false)}
          >
            {link.label}
          </a>
        </li>
      {/each}
    </ul>
  </nav>
  <div class="header-end">
    {#if data.me}
      <button
        type="button"
        class="button"
        aria-label="Open command palette"
        onclick={() => (paletteOpen = true)}
      >
        Jump (Ctrl+K)
      </button>
      <a
        href="/notifications"
        aria-current={current("/notifications") ? "page" : undefined}
        data-sveltekit-preload-data="off"
        data-sveltekit-reload
      >
        Notifications{#if data.me.unread_notifications}
          <strong>({data.me.unread_notifications} unread)</strong>
        {/if}
      </a>
      <span>{data.me.sub}</span>
      <form
        method="POST"
        action="/signin?/signout"
        {@attach fromAction(enhance)}
      >
        <button type="submit" class="button">Sign out</button>
      </form>
    {:else}
      <a href="/signin">Sign in</a>
    {/if}
    <ThemePicker
      label="Theme"
      themesUrl="/assets/themes/"
      themes={[
        "light",
        "dark",
        "light-high-contrast",
        "dark-high-contrast",
        "united-kingdom-government-digital-service",
        "united-kingdom-national-health-service-england-for-practitioners",
      ]}
      themeLabels={{
        "united-kingdom-government-digital-service": "GOV.UK Design System",
        "united-kingdom-national-health-service-england-for-practitioners":
          "NHS England",
      }}
      systemLabel="Follow this device"
      defaultValue="system"
    />
    <TextSizePicker
      label="Text size"
      sizes={[
        "largest",
        "larger",
        "large",
        "normal",
        "small",
        "smaller",
        "smallest",
      ]}
      defaultValue="normal"
      storageKey="lily-text-size"
    />
  </div>
</header>

<main id="main-content" tabindex="-1">
  {#if !data.me && data.problem && page.url.pathname !== "/signin"}
    <ErrorNotice message={data.problem} />
    <p><a class="button" href="/signin">Sign in</a></p>
  {/if}
  {#key page.url.pathname}
    {@render children()}
  {/key}
</main>
<CommandPalette bind:open={paletteOpen} me={data.me} />

<style>
  .topbar {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 1rem;
    padding: 0.75rem 1.5rem;
    background: var(--esm-surface);
    border-bottom: 1px solid var(--esm-border);
  }
  .hamburger {
    width: 2.5rem;
    height: 2.5rem;
    font-size: 1.25rem;
    color: inherit;
    background: transparent;
    border: 1px solid var(--esm-border);
    border-radius: var(--esm-radius);
    cursor: pointer;
  }
  .brand {
    font-weight: 700;
    color: inherit;
    text-decoration: none;
  }
  nav {
    display: none;
    position: absolute;
    top: 100%;
    inset-inline-start: 1.5rem;
    z-index: 20;
    min-width: 16rem;
    padding: 0.5rem;
    background: var(--esm-surface);
    border: 1px solid var(--esm-border);
    border-radius: var(--esm-radius);
  }
  nav.open {
    display: block;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  nav a {
    display: block;
    padding: 0.5rem;
    color: inherit;
    border-radius: var(--esm-radius);
  }
  nav a[aria-current="page"] {
    background: var(--esm-primary);
    color: var(--esm-primary-fg);
  }
  .header-end {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    margin-inline-start: auto;
  }
  .header-end a {
    padding-block: 0.5rem;
  }
  .header-end form {
    margin: 0;
  }
  main {
    width: 100%;
    padding: 1rem 2rem 3rem;
  }
</style>
