<script lang="ts">
  import { page } from "$app/state";
  import type { Snippet } from "svelte";

  let { children }: { children: Snippet } = $props();

  const sections = [
    { href: "/admin", label: "Departments" },
    { href: "/admin/workflows", label: "Workflow builder" },
    { href: "/admin/catalogue", label: "Catalogue items" },
    { href: "/admin/sla", label: "Service level (SLA) policies" },
    { href: "/admin/assets", label: "Assets" },
    { href: "/admin/macros", label: "Macros" },
    { href: "/admin/runbooks", label: "Runbooks" },
    { href: "/admin/flows", label: "Guided flows" },
    { href: "/admin/schedules", label: "Schedules" },
    { href: "/admin/status", label: "Service status" },
    { href: "/admin/federation", label: "Federation" },
    { href: "/admin/connectors", label: "Connectors" },
    { href: "/admin/ai", label: "AI & similar wording" },
    { href: "/admin/webhooks", label: "Webhooks" },
  ];
</script>

<nav aria-label="Administration">
  <ul class="row">
    {#each sections as s (s.href)}
      <li>
        <a
          href={s.href}
          aria-current={page.url.pathname === s.href ? "page" : undefined}
        >
          {s.label}
        </a>
      </li>
    {/each}
  </ul>
</nav>
{@render children()}

<style>
  ul {
    list-style: none;
    padding: 0;
  }
  a {
    display: inline-block;
    min-height: 24px;
  }
  a[aria-current="page"] {
    font-weight: 700;
  }
</style>
