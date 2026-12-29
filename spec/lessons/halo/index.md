# Lessons from HaloITSM

Assessment of HaloITSM based on the [PCMag review](https://www.pcmag.com/reviews/haloitsm?googsrc=ai-uk)
and its ticket workspace screenshot (`01Xuuj9lal7gCc4wT1DZ9z0-10`, inspected 2026-12-29).
Ideas only — no proprietary wording, schemas, or source were taken.

> Note: Direct HTTP fetch of the PCMag article returned `403`, so this review relies on
> web-search summaries of the PCMag review alongside direct inspection of the screenshot.

## What HaloITSM does well

1. **Clear, scannable case workspace.** The ticket screen puts a compact breadcrumb strip,
   a horizontal pill action bar (`Escalation`, `Email User`, `Add Note`, `Re-Assign`,
   `Resolve Ticket`), a crisp record-code badge (`[IN-0002997]`) with title, a teal
   chevron stage pipeline (`Triage → In Progress → Resolved`) with timestamps, an
   underlined section tab bar (`Progress`, `Related Assets`, `AI Insights`, `Additional Fields`,
   `View Log`), and clean activity cards with avatar + actor + status pill.
2. **All-inclusive capabilities without tier-gating.** Reviewers highlight that HaloITSM
   includes ITIL practices (incidents, major incidents, problems, changes, requests),
   asset/CMDB tracking, project management, SLAs, self-service, and AI triage/summarisation
   in one platform rather than locking essentials behind add-ons.
3. **Strong CMDB & lifecycle visibility.** Hardware and software assets tie directly into
   related cases and multi-site dependency views.
4. **Built-in AI triage and knowledge drafting.** Automated classification, sentiment-based
   escalation, resolution summaries, and suggested knowledge articles reduce agent toil.
5. **High configurability across departments.** Works for IT and non-IT teams (such as HR)
   with structured workflows instead of chaotic email queues.

## Trade-offs and cautions noted by reviewers

- **Initial setup complexity.** Deep configurability creates an overwhelming admin surface
  for new teams. ESM should counter this with opinionated defaults, starter packs per
  department, and progressive disclosure rather than exposing every toggle at once.
- **Price and licensing overhead.** Commercial per-agent pricing (~$95/agent/month) is steep
  for smaller teams. ESM's open, self-hosted, single-binary + PostgreSQL footprint is an
  advantage to preserve.
- **Left icon sidebar vs. ESM's shell rule.** HaloITSM uses a permanent dark-teal vertical
  icon rail on the left. ESM's UI contract keeps a **top navigation bar with the hamburger
  leftmost and no sidebar** so desktop and narrow screens keep maximum horizontal width for
  tables and forms. We adopt HaloITSM's *case workspace hierarchy* (breadcrumb, pill toolbar,
  chevron stage bar, section strip, activity cards) without adding a sidebar.

## Assessment against ESM today

| HaloITSM strength | Current ESM state | Advice |
| --- | --- | --- |
| Case workspace visual hierarchy | Now adopting breadcrumb, pill action bar, chevron stage stepper, section strip, and avatar activity cards using Lily components | Keep strict CSP, Lily theme tokens, high-contrast WCAG 2.2 AA compliance, and one primary button per screen |
| Record-code formatting (`[IN-0002997]`) | Cases have `kind` (`request`, `incident`, `problem`, `change`) and `number` | Display compact kind-prefixed codes (`RQ`, `IN`, `PR`, `CH`) on case headers while keeping numeric URLs/confirmations |
| Multi-case tabs in workspace | Single case view at `/cases/[id]` | Keep URL-based navigation; consider a recent-cases strip later rather than stateful in-app browser tabs |
| Major incident mode & dedicated queues | Case kinds (`incident`, `problem`, `change`, `request`) exist; no major-incident flag or status page | Add major-incident flagging and child-incident linking next |
| CMDB & asset impact | Asset register editing, retirement, and visible cases per asset (`GET /api/assets/{id}/cases`) are built | Add asset-to-asset dependencies only if needed; keep out of scope of a full CMDB (§2) |
| AI triage, summarisation & KB drafting | Lexical self-service only (§8.4, OQ-3) | Keep AI pluggable and opt-in with customer-owned model tenancy and strict privacy boundaries |
| Supplier logging & appointments | Not built | Keep external supplier handoff via signed webhooks; evaluate scheduling only if requested |
| Admin onboarding simplicity | Manual department, workflow, catalogue, and SLA setup | Build one-click department starter packs (HR, IT, Facilities, Legal, Finance) to avoid HaloITSM's steep initial setup curve |

## Concrete ideas added to the backlog

1. **Halo-inspired case workspace in SvelteKit + Lily** (implemented next): breadcrumb nav,
   pill quick-action toolbar, `[KIND-NUMBER]` code badge, teal chevron status pipeline,
   underlined section jump bar, and avatar-headed activity cards.
2. **Department starter packs** to eliminate initial setup complexity (the top con cited in
   the HaloITSM review).
3. **Major incident mode** with linked child incidents and stakeholder updates.
4. **Canned responses / agent macros** and quick "Resolve with note" action.
5. **Pluggable AI insights tab** (triage suggestion, resolution summary, draft KB article)
   gated behind customer-chosen model policy (OQ-3) and never sending restricted case content
   without explicit tenant opt-in.
6. **Saved queue views / kind filters** (`Incidents`, `Requests`, `Problems`, `Changes`,
   `My Work`) on `/cases` so agents can jump directly to their work queue in one click.

## Strategic positioning against HaloITSM

Rather than competing feature-for-feature on general-purpose IT/MSP tooling, ESM's strongest
advantage in regulated public-sector and multi-entity enterprise deployments is solving the
structural friction commercial per-agent tools struggle with:

- **Statutory multilingual parity** (paired-language catalogue/KB/SLA content, Active Offer
  language-skill routing, and small-group-suppressed parity reporting).
- **Federated multi-entity brokering** (explicit, signed cross-entity ticket/change handoffs
  that preserve forced PostgreSQL tenant RLS rather than weakening it).
- **Operational safety & non-IT shared services** (hazard risk scoring on Change/Major
  Incident, site/building/maintenance/clearance metadata on field assets, and ready-to-run
  HR, Facilities & Estates, and FOI/statutory complaint templates).
- **Open-source public-sector economics** (zero per-agent licensing friction under the
  existing multi-licence including `OGL-UK-3.0`, single-command sovereign deployment, and
  pre-completed DPIA / ISO 27001 / Cyber Essentials Plus procurement packs).
