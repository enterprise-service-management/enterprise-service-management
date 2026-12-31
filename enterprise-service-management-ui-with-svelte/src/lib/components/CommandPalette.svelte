<script lang="ts">
  import { tick } from "svelte";
  import { goto } from "$app/navigation";
  import { Command } from "@lilydesignsystem/svelte-headless";
  import type { Me } from "#lib/api/types.js";

  let { open = $bindable(false), me }: { open: boolean; me: Me | null } =
    $props();

  let query = $state("");
  let panel = $state<HTMLDivElement | null>(null);

  interface Action {
    label: string;
    group: string;
    href: string;
    show: boolean;
  }

  const staff = $derived(!!me && (me.admin || me.departments.length > 0));
  const admin = $derived(!!me?.admin);

  const actions = $derived<Action[]>(
    me
      ? [
          { label: "Service portal", group: "Portal", href: "/", show: true },
          { label: "All cases", group: "Cases", href: "/cases", show: true },
          {
            label: "My Work",
            group: "Cases",
            href: "/cases?assigned=true",
            show: true,
          },
          {
            label: "Incidents",
            group: "Cases",
            href: "/cases?kind=incident",
            show: true,
          },
          {
            label: "Requests",
            group: "Cases",
            href: "/cases?kind=request",
            show: true,
          },
          {
            label: "Problems",
            group: "Cases",
            href: "/cases?kind=problem",
            show: true,
          },
          {
            label: "Changes",
            group: "Cases",
            href: "/cases?kind=change",
            show: true,
          },
          { label: "Ready tasks", group: "Work", href: "/tasks", show: true },
          {
            label: "Approval cover",
            group: "Work",
            href: "/tasks/cover",
            show: true,
          },
          {
            label: "Notifications",
            group: "Work",
            href: "/notifications",
            show: true,
          },
          {
            label: "Knowledge base",
            group: "Self-service",
            href: "/knowledge",
            show: true,
          },
          {
            label: "Agent macros",
            group: "Admin",
            href: "/admin/macros",
            show: staff,
          },
          {
            label: "Insight & analytics",
            group: "Staff",
            href: "/insight",
            show: staff,
          },
          {
            label: "Document extraction",
            group: "Staff",
            href: "/documents",
            show: staff,
          },
          {
            label: "Departments & retention",
            group: "Admin",
            href: "/admin",
            show: admin,
          },
          {
            label: "Workflows",
            group: "Admin",
            href: "/admin/workflows",
            show: admin,
          },
          {
            label: "Catalogue items",
            group: "Admin",
            href: "/admin/catalogue",
            show: admin,
          },
          {
            label: "SLA policies",
            group: "Admin",
            href: "/admin/sla",
            show: admin,
          },
          {
            label: "Assets",
            group: "Admin",
            href: "/admin/assets",
            show: admin,
          },
          {
            label: "Webhooks",
            group: "Admin",
            href: "/admin/webhooks",
            show: admin,
          },
          { label: "Audit log", group: "Admin", href: "/audit", show: admin },
        ].filter((a) => a.show)
      : [],
  );

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return actions;
    return actions.filter(
      (a) =>
        a.label.toLowerCase().includes(q) || a.group.toLowerCase().includes(q),
    );
  });

  $effect(() => {
    if (open) {
      query = "";
      void tick().then(() => {
        panel?.querySelector<HTMLInputElement>("input")?.focus();
      });
    }
  });

  function close() {
    open = false;
  }

  function choose(href: string) {
    open = false;
    void goto(href);
  }

  function onPanelKey(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      close();
    } else if (event.key === "Enter" && filtered.length > 0) {
      const active = document.activeElement;
      if (active?.tagName === "INPUT") {
        event.preventDefault();
        choose(filtered[0]!.href);
      }
    }
  }
</script>

{#if open && me}
  <div
    class="palette-backdrop"
    role="dialog"
    aria-modal="true"
    aria-label="Command palette"
    tabindex="-1"
    onkeydown={onPanelKey}
  >
    <div class="palette-panel" bind:this={panel}>
      <div class="palette-header">
        <strong>Jump to</strong>
        <button type="button" class="button" onclick={close}>Close</button>
      </div>
      <Command
        label="Jump to a page or queue"
        placeholder="Type to filter (e.g. Assets, Incidents, Tasks)…"
        bind:value={query}
      >
        <ul class="palette-list">
          {#each filtered as action (action.href)}
            <li>
              <button
                type="button"
                class="palette-item"
                onclick={() => choose(action.href)}
              >
                <span>{action.label}</span>
                <span class="palette-group">{action.group}</span>
              </button>
            </li>
          {:else}
            <li class="palette-empty">No matching destinations.</li>
          {/each}
        </ul>
      </Command>
    </div>
  </div>
{/if}
