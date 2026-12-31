<script lang="ts">
  import { goto, invalidateAll } from "$app/navigation";
  import {
    Avatar,
    AvatarText,
    Badge,
    BreadcrumbLink,
    BreadcrumbList,
    BreadcrumbListItem,
    BreadcrumbNav,
    StatusTag,
    StepList,
    StepListItem,
    ToolBar,
    ToolBarButton,
  } from "@lilydesignsystem/svelte-headless";
  import { api, messageOf, submissionKeys } from "#lib/api/client.js";
  import type {
    AiActionProposal,
    AttachmentMeta,
    CaseAccess,
    ChangeScheduleResult,
    FederatedLink,
    Priority,
    Relation,
    Status,
    Task,
    TriageSuggestion,
  } from "#lib/api/types.js";
  import {
    assignmentChange,
    canComment,
    canRequestErasure,
    canReprioritise,
    caseCode,
    caseStages,
    hazardBand,
    initials,
    linkView,
    RELATIONS,
    statusChoices,
    taskDecisions,
  } from "#lib/case-view.js";
  import ErrorNotice from "#lib/components/ErrorNotice.svelte";
  import { dateTime, words } from "#lib/format.js";
  import { PRESENCE_EVERY_MS, presenceDue } from "#lib/presence.js";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  const found = $derived(data.found);
  const me = $derived(data.me);
  const choices = $derived(me ? statusChoices(found, me) : []);
  const fields = $derived(Object.entries(found.form_data ?? {}));
  const code = $derived(caseCode(found.kind, found.number));
  const stages = $derived(caseStages(found.status));
  const hasOpenTasks = $derived(
    found.tasks.some((t) => t.state === "pending" || t.state === "ready"),
  );
  const canQuickResolve = $derived(
    found.can_work && choices.includes("resolved") && !hasOpenTasks,
  );

  function jumpTo(id: string) {
    document.getElementById(id)?.scrollIntoView({ behavior: "smooth" });
  }

  let next = $state("");
  // Start from the case, and follow it again after each save or navigation.
  let assignee = $derived(found.assignee ?? "");
  let priority = $derived(found.priority);
  const change = $derived(assignmentChange(found, assignee, priority));
  const priorities: Priority[] = ["low", "normal", "high", "urgent"];
  const others = $derived(data.others.filter((c) => c.id !== found.id));
  const relations = Object.entries(RELATIONS) as [Relation, string][];
  let relation = $state<Relation>("relates_to");
  let other = $state("");
  let subCatalogue = $state("");
  let subSubject = $state("");
  let subCreated = $state<{ id: string; number: number } | null>(null);
  let tag = $state("");
  let body = $state("");
  let internal = $state(false);
  let emailReply = $state(false);
  let emailQueued = $state(false);
  let peers = $state<{ actor: string; activity: string }[]>([]);
  let broadcastBody = $state("");
  let broadcastResolveChildren = $state(false);
  let broadcastStatus = $state<string | null>(null);
  let hazardLikelihood = $derived(String(found.hazard_likelihood ?? 2));
  let hazardSeverity = $derived(String(found.hazard_severity ?? 2));
  let hazardSummary = $derived(found.hazard_summary ?? "");
  let hazardStatus = $state<string | null>(null);
  const hazardScore = $derived(
    Number(hazardLikelihood) * Number(hazardSeverity),
  );
  const currentHazardScore = $derived(
    found.hazard_likelihood && found.hazard_severity
      ? found.hazard_likelihood * found.hazard_severity
      : null,
  );
  let selectedMacro = $state("");
  let mentionUser = $state("");
  let selectedRunbook = $state("");
  let runbookNotice = $state<string | null>(null);
  let draftNotice = $state<string | null>(null);
  let pirCatalogue = $state("");
  let pirRunbook = $state("");
  let pirResult = $state<{
    pir_case_id: string | null;
    pir_case_number: number | null;
    steps_added: number;
  } | null>(null);
  let changeType = $derived<"standard" | "normal" | "emergency">(
    found.change_type ?? "normal",
  );
  let plannedStart = $derived(
    found.planned_start ? found.planned_start.slice(0, 16) : "",
  );
  let plannedEnd = $derived(
    found.planned_end ? found.planned_end.slice(0, 16) : "",
  );
  let scheduleResult = $state<ChangeScheduleResult | null>(null);
  let attachments = $state<AttachmentMeta[] | null>(null);
  let attachmentsLoading = $state(false);
  let attachmentFile = $state<File | null>(null);
  let attachmentNotice = $state<string | null>(null);
  let aiMode = $state<"summary" | "triage" | "draft_reply" | "draft_kb">(
    "summary",
  );
  let aiOutput = $state<string | null>(null);
  let aiTruncated = $state(false);
  let aiActions = $state<AiActionProposal[] | null>(null);
  let aiLoading = $state(false);
  let aiTool = $state<"set_priority" | "comment_draft" | "draft_kb">(
    "set_priority",
  );
  let aiPriorityArg = $state<Priority>("high");
  let aiTextArg = $state("");
  let aiTitleArg = $state("");
  let aiRationale = $state("");
  let aiNotice = $state<string | null>(null);
  const departmentMacros = $derived(
    data.macros.filter((m) => m.department === found.department),
  );

  function toBase64(bytes: Uint8Array): string {
    let binary = "";
    for (let i = 0; i < bytes.length; i += 0x8000) {
      binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    }
    return btoa(binary);
  }

  async function loadAttachments(event?: Event) {
    if (event && !(event.currentTarget as HTMLDetailsElement).open) return;
    attachmentsLoading = true;
    problem = null;
    try {
      const res = await api<{ items: AttachmentMeta[] }>(
        `/cases/${found.id}/attachments`,
      );
      attachments = res.items ?? [];
    } catch (e) {
      problem = messageOf(e);
    } finally {
      attachmentsLoading = false;
    }
  }

  function onAttachmentSelected(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    attachmentFile = input.files?.[0] ?? null;
  }

  async function uploadAttachment(event: SubmitEvent) {
    event.preventDefault();
    if (!attachmentFile) return;
    busy = true;
    problem = null;
    attachmentNotice = null;
    try {
      const bytes = new Uint8Array(await attachmentFile.arrayBuffer());
      const contentType = attachmentFile.type || "text/plain";
      await api(`/cases/${found.id}/attachments`, {
        method: "POST",
        body: {
          filename: attachmentFile.name,
          content_type: contentType,
          data_base64: toBase64(bytes),
        },
      });
      attachmentNotice = `Uploaded "${attachmentFile.name}".`;
      attachmentFile = null;
      await loadAttachments();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function removeAttachment(id: string, filename: string) {
    busy = true;
    problem = null;
    attachmentNotice = null;
    try {
      await api(`/attachments/${id}`, { method: "DELETE" });
      attachmentNotice = `Deleted "${filename}".`;
      await loadAttachments();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function loadAiActions(event?: Event) {
    if (event && !(event.currentTarget as HTMLDetailsElement).open) return;
    aiLoading = true;
    problem = null;
    try {
      const res = await api<{ items: AiActionProposal[] }>(
        `/cases/${found.id}/ai/actions`,
      );
      aiActions = res.items ?? [];
    } catch (e) {
      problem = messageOf(e);
    } finally {
      aiLoading = false;
    }
  }

  async function runAiAssist(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    aiOutput = null;
    aiTruncated = false;
    try {
      const res = await api<{ output: string; truncated: boolean }>(
        `/cases/${found.id}/ai/assist`,
        {
          method: "POST",
          body: { mode: aiMode },
        },
      );
      aiOutput = res.output;
      aiTruncated = res.truncated;
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function proposeAiAction(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    aiNotice = null;
    try {
      const args =
        aiTool === "set_priority"
          ? { priority: aiPriorityArg }
          : aiTool === "comment_draft"
            ? { body: aiTextArg.trim(), internal: true }
            : { title: aiTitleArg.trim(), body: aiTextArg.trim() };
      await api(`/cases/${found.id}/ai/actions`, {
        method: "POST",
        body: {
          tool: aiTool,
          arguments: args,
          rationale: aiRationale.trim(),
        },
      });
      aiNotice = `Proposed "${aiTool}" — awaiting a colleague's approval.`;
      aiRationale = "";
      aiTextArg = "";
      aiTitleArg = "";
      await loadAiActions();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function decideAiAction(
    actionId: string,
    decision: "approve" | "reject",
  ) {
    busy = true;
    problem = null;
    aiNotice = null;
    try {
      await api(`/cases/${found.id}/ai/actions/${actionId}/decide`, {
        method: "POST",
        body: { decision },
      });
      aiNotice =
        decision === "approve"
          ? "AI action approved and applied."
          : "AI action rejected.";
      await Promise.all([loadAiActions(), invalidateAll()]);
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  function insertMention() {
    if (!mentionUser) return;
    body = `${body}${body && !body.endsWith(" ") ? " " : ""}@${mentionUser} `;
    mentionUser = "";
  }

  async function applyRunbook(event: SubmitEvent) {
    event.preventDefault();
    if (!selectedRunbook) return;
    busy = true;
    problem = null;
    runbookNotice = null;
    try {
      const res = await api<{ runbook: string; steps_added: number }>(
        `/cases/${found.id}/runbooks/${encodeURIComponent(selectedRunbook)}/apply`,
        { method: "POST" },
      );
      runbookNotice = `Applied runbook "${res.runbook}" (${res.steps_added} steps added).`;
      selectedRunbook = "";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function draftKbFromResolution() {
    busy = true;
    problem = null;
    draftNotice = null;
    try {
      const res = await api<{ id: string; title: string }>(
        `/cases/${found.id}/draft-article`,
        { method: "POST", body: {} },
      );
      draftNotice = `Unpublished draft "${res.title}" saved to Knowledge Base for review.`;
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function initiatePir(event: SubmitEvent) {
    event.preventDefault();
    if (!pirCatalogue && !pirRunbook) return;
    busy = true;
    problem = null;
    pirResult = null;
    try {
      pirResult = await api<{
        pir_case_id: string | null;
        pir_case_number: number | null;
        steps_added: number;
      }>(`/cases/${found.id}/pir`, {
        method: "POST",
        body: {
          catalogue_key: pirCatalogue || null,
          runbook_key: pirRunbook || null,
        },
      });
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function saveChangeSchedule(event: SubmitEvent) {
    event.preventDefault();
    if (!plannedStart || !plannedEnd) return;
    busy = true;
    problem = null;
    scheduleResult = null;
    try {
      const toRfc3339 = (v: string) =>
        v.includes("Z") || /[+-]\d\d:\d\d$/.test(v) ? v : `${v}:00Z`;
      scheduleResult = await api<ChangeScheduleResult>(
        `/cases/${found.id}/schedule`,
        {
          method: "PUT",
          body: {
            change_type: changeType,
            planned_start: toRfc3339(plannedStart),
            planned_end: toRfc3339(plannedEnd),
          },
        },
      );
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  function applyMacro() {
    const chosen = departmentMacros.find((m) => m.id === selectedMacro);
    if (!chosen) return;
    body = chosen.body;
    internal = chosen.internal;
    if (internal) emailReply = false;
  }

  // Derived, so that the effect below runs again only when one of them changes:
  // never for each character of the draft.
  const presenceCase = $derived(found.can_work ? found.id : null);
  const presenceActivity = $derived(body.trim() ? "replying" : "viewing");
  const caseId = $derived(found.id);
  // When the person last did something here. Not state: input must not rerun
  // the effect below.
  let lastInput = Date.now();
  // Opening another case is something they did.
  $effect(() => {
    if (caseId) lastInput = Date.now();
  });

  $effect(() => {
    const id = presenceCase;
    if (!id) {
      peers = [];
      return;
    }
    const activity = presenceActivity;
    let active = true;
    const ping = async () => {
      if (!presenceDue(Date.now(), lastInput, document.hidden)) return;
      try {
        const res = await api<{
          others: { actor: string; activity: string }[];
        }>(`/cases/${id}/presence`, {
          method: "POST",
          body: { activity },
        });
        if (active) peers = res.others;
      } catch {
        // Presence is advisory; never block case work.
      }
    };
    /** The person is back, or still here. Say so at once if posting had stopped. */
    const input = () => {
      const stopped = !presenceDue(Date.now(), lastInput, false);
      lastInput = Date.now();
      if (stopped) void ping();
    };
    const shown = () => {
      if (document.hidden) return;
      lastInput = Date.now();
      void ping();
    };
    const inputs = [
      "input",
      "keydown",
      "pointerdown",
      "pointermove",
      "touchstart",
      "wheel",
    ];
    const options = { capture: true, passive: true };
    for (const name of inputs) window.addEventListener(name, input, options);
    document.addEventListener("visibilitychange", shown);
    void ping();
    const timer = setInterval(() => void ping(), PRESENCE_EVERY_MS);
    return () => {
      active = false;
      clearInterval(timer);
      for (const name of inputs) {
        window.removeEventListener(name, input, options);
      }
      document.removeEventListener("visibilitychange", shown);
    };
  });

  async function spawnSubcase(event: SubmitEvent) {
    event.preventDefault();
    if (!subCatalogue) return;
    busy = true;
    problem = null;
    subCreated = null;
    try {
      subCreated = await api<{ id: string; number: number }>(
        `/cases/${found.id}/subcases`,
        {
          method: "POST",
          body: {
            catalogue_key: subCatalogue,
            subject: subSubject.trim(),
          },
        },
      );
      subCatalogue = "";
      subSubject = "";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function saveHazard(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    hazardStatus = null;
    try {
      const res = await api<{ score: number; band: string }>(
        `/cases/${found.id}/hazard`,
        {
          method: "PUT",
          body: {
            likelihood: Number(hazardLikelihood),
            severity: Number(hazardSeverity),
            summary: hazardSummary.trim() || null,
          },
        },
      );
      hazardStatus = `Safety hazard saved: ${res.score}/25 (${res.band}).`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function sendBroadcast(event: SubmitEvent) {
    event.preventDefault();
    const text = broadcastBody.trim();
    if (!text) return;
    busy = true;
    problem = null;
    broadcastStatus = null;
    try {
      const res = await api<{
        children_updated: number;
        children_resolved: number;
      }>(`/cases/${found.id}/broadcast`, {
        method: "POST",
        body: { body: text, resolve_children: broadcastResolveChildren },
      });
      broadcastBody = "";
      broadcastResolveChildren = false;
      broadcastStatus = `Broadcast sent to ${res.children_updated} linked ${res.children_updated === 1 ? "case" : "cases"} (${res.children_resolved} resolved).`;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function resolveWithNote() {
    const note = body.trim();
    if (!note || internal) return;
    if (
      await send("", "PATCH", { status: "resolved", resolution_note: note })
    ) {
      body = "";
      internal = false;
      emailReply = false;
      selectedMacro = "";
    }
  }
  let notes = $state<Record<string, string>>({});
  let problem = $state<string | null>(null);
  let busy = $state(false);

  const canInspectAccess = $derived(
    found.can_work || Boolean(me?.admin && !found.restricted),
  );
  let accessReport = $state<CaseAccess | null>(null);
  let accessLoading = $state(false);
  let accessProblem = $state<string | null>(null);

  let triageData = $state<TriageSuggestion | null>(null);
  let triageLoading = $state(false);
  let knownErrorFlag = $derived(Boolean(found.known_error));
  let workaroundText = $derived(found.workaround ?? "");
  let workaroundStatus = $state<string | null>(null);

  async function loadTriage(event: Event) {
    const details = event.currentTarget as HTMLDetailsElement;
    if (!details.open || triageData || triageLoading) return;
    triageLoading = true;
    try {
      triageData = await api<TriageSuggestion>("/cases/triage", {
        method: "POST",
        body: {
          subject: found.subject,
          description: found.description ?? "",
          exclude_case_id: found.id,
          limit: 5,
        },
      });
    } catch (e) {
      problem = messageOf(e);
    } finally {
      triageLoading = false;
    }
  }

  async function saveWorkaround(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    problem = null;
    workaroundStatus = null;
    try {
      await api(`/cases/${found.id}/workaround`, {
        method: "PUT",
        body: {
          known_error: knownErrorFlag,
          workaround: workaroundText.trim() || null,
        },
      });
      workaroundStatus = knownErrorFlag
        ? "Known Error workaround saved."
        : "Workaround updated.";
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  let fedLinks = $state<FederatedLink[] | null>(null);
  let fedLoading = $state(false);
  let fedPeerKey = $state("");
  let fedMode = $state<"co_own" | "warm_transfer" | "child">("co_own");
  let fedNote = $state("");
  let fedConfirmRestricted = $state(false);
  let fedNotice = $state("");

  async function loadFederation(event: Event) {
    const details = event.currentTarget as HTMLDetailsElement;
    if (!details.open || fedLinks || fedLoading) return;
    fedLoading = true;
    try {
      const res = await api<{ items: FederatedLink[] }>(
        `/cases/${found.id}/federation`,
      );
      fedLinks = res.items ?? [];
    } catch (e) {
      problem = messageOf(e);
    } finally {
      fedLoading = false;
    }
  }

  async function federateNow(event: SubmitEvent) {
    event.preventDefault();
    if (!fedPeerKey.trim()) return;
    busy = true;
    problem = null;
    fedNotice = "";
    try {
      const res = await api<{ peer_key: string; mode: string }>(
        `/cases/${found.id}/federate`,
        {
          method: "POST",
          body: {
            peer_key: fedPeerKey.trim(),
            mode: fedMode,
            note: fedNote.trim() || null,
            confirm_restricted: fedConfirmRestricted,
          },
        },
      );
      fedNotice = `Signed ${res.mode.replace("_", " ")} envelope created for peer "${res.peer_key}".`;
      fedNote = "";
      fedLinks = null;
      await invalidateAll();
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function loadAccess(event: Event) {
    const details = event.currentTarget as HTMLDetailsElement;
    if (!details.open || accessReport || accessLoading) return;
    accessLoading = true;
    accessProblem = null;
    try {
      accessReport = await api<CaseAccess>(`/cases/${found.id}/access`);
    } catch (e) {
      accessProblem = messageOf(e);
    } finally {
      accessLoading = false;
    }
  }

  const keys = submissionKeys();

  async function send(
    path: string,
    method: string,
    payload?: unknown,
  ): Promise<boolean> {
    busy = true;
    problem = null;
    try {
      const url = `/cases/${found.id}${path}`;
      const keyed =
        method === "PATCH" ||
        path === "/comments" ||
        path.startsWith("/tasks/");
      await api(url, {
        method,
        body: payload,
        ...(keyed ? { idempotencyKey: keys.forBody(url, payload) } : {}),
      });
      await invalidateAll();
      keys.finish(url);
      return true;
    } catch (e) {
      problem = messageOf(e);
      return false;
    } finally {
      busy = false;
    }
  }

  let confirmation = $state("");
  let rating = $state("5");
  let ratedNow = $state(false);

  async function submitRating(event: SubmitEvent) {
    event.preventDefault();
    if (await send("/satisfaction", "POST", { rating: Number(rating) })) {
      ratedNow = true;
    }
  }

  async function setHold(held: boolean) {
    if (
      !held &&
      !confirm(
        `Release the hold on case ${found.number}? Scheduled erasure may run immediately.`,
      )
    )
      return;
    confirmation = "";
    await send("/legal-hold", "PUT", { legal_hold: held });
  }

  async function erase(event: SubmitEvent) {
    event.preventDefault();
    if (!canRequestErasure(found) || confirmation !== String(found.number))
      return;
    busy = true;
    problem = null;
    try {
      await api(`/cases/${found.id}/erase`, {
        method: "POST",
        body: { number: found.number },
      });
      await goto("/cases", { replaceState: true, invalidateAll: true });
    } catch (e) {
      problem = messageOf(e);
    } finally {
      busy = false;
    }
  }

  async function changeStatus(event: SubmitEvent) {
    event.preventDefault();
    if (next && (await send("", "PATCH", { status: next as Status })))
      next = "";
  }

  async function assign(event: SubmitEvent) {
    event.preventDefault();
    if (change) await send("", "PATCH", change);
  }

  async function link(event: SubmitEvent) {
    event.preventDefault();
    if (await send("/links", "POST", { to: other, relation })) other = "";
  }

  async function attach(event: SubmitEvent) {
    event.preventDefault();
    if (await send("/assets", "POST", { tag: tag.trim() })) tag = "";
  }

  const canRemove = $derived(
    me?.admin && found.can_work && found.legal_hold === false,
  );

  async function remove(path: string | null, question: string) {
    if (path && canRemove && !busy && confirm(question))
      await send(path, "DELETE");
  }

  async function comment(event: SubmitEvent) {
    event.preventDefault();
    emailQueued = false;
    const notify = found.can_email && !internal && emailReply;
    if (
      await send("/comments", "POST", {
        body,
        internal: found.can_work && internal,
        ...(notify ? { email_reply: true } : {}),
      })
    ) {
      emailQueued = !!notify;
      body = "";
      internal = false;
      emailReply = false;
    }
  }

  const decide = (task: Task, decision: string) =>
    send(`/tasks/${encodeURIComponent(task.key)}`, "POST", {
      decision,
      note: notes[task.key] ?? "",
    });

  const decisionWords = {
    done: "Mark done",
    approve: "Approve",
    reject: "Reject",
  };
</script>

<BreadcrumbNav label="Case location" class="case-breadcrumb">
  <BreadcrumbList class="crumb-list">
    <BreadcrumbListItem>
      <BreadcrumbLink href="/cases">Cases</BreadcrumbLink>
    </BreadcrumbListItem>
    <BreadcrumbListItem>
      <BreadcrumbLink
        href="/cases?queue={encodeURIComponent(
          found.queue ?? found.department,
        )}"
      >
        {found.department}
      </BreadcrumbLink>
    </BreadcrumbListItem>
    <BreadcrumbListItem current={true}>{code}</BreadcrumbListItem>
  </BreadcrumbList>
</BreadcrumbNav>

<ToolBar label="Case actions" class="action-bar">
  <a class="pill-action" href="/cases">Back to cases</a>
  {#if found.can_work}
    <ToolBarButton
      class="pill-action"
      onclick={() => jumpTo("assignment-heading")}
    >
      Re-Assign
    </ToolBarButton>
  {/if}
  {#if me && canComment(found, me)}
    <ToolBarButton
      class="pill-action"
      onclick={() => jumpTo("comments-heading")}
    >
      {found.can_email ? "Email / Add Note" : "Add Note"}
    </ToolBarButton>
  {/if}
  <ToolBarButton class="pill-action" onclick={() => jumpTo("tasks-heading")}>
    Tasks ({found.tasks.length})
  </ToolBarButton>
  {#if found.assets.length > 0 || found.can_work}
    <ToolBarButton class="pill-action" onclick={() => jumpTo("assets-heading")}>
      Related Assets ({found.assets.length})
    </ToolBarButton>
  {/if}
  {#if canQuickResolve}
    <ToolBarButton
      class="pill-action"
      disabled={busy}
      onclick={() => send("", "PATCH", { status: "resolved" })}
    >
      Resolve Case
    </ToolBarButton>
  {/if}
</ToolBar>

<header class="case-header">
  <div class="case-title-row">
    <Badge class="kind-badge">[{code}]</Badge>
    <h1>Case {found.number}: {found.subject}</h1>
  </div>
  <div class="case-meta-pills">
    {#if found.major_incident}
      <StatusTag class="meta-pill status-pill">Major incident</StatusTag>
    {/if}
    {#if currentHazardScore !== null}
      <StatusTag class="meta-pill">
        Hazard {currentHazardScore}/25 ({hazardBand(currentHazardScore)})
      </StatusTag>
    {/if}
    <StatusTag class="meta-pill status-pill">{words(found.status)}</StatusTag>
    <StatusTag class="meta-pill">{words(found.priority)} priority</StatusTag>
    <StatusTag class="meta-pill">
      {found.department}{found.restricted ? " (restricted)" : ""}
    </StatusTag>
  </div>
</header>

{#if peers.length > 0}
  <p role="status" class="card">
    Also active on this case:
    {peers.map((p) => `${p.actor} (${p.activity})`).join(", ")}
  </p>
{/if}

{#if found.linked_known_errors && found.linked_known_errors.length > 0}
  <section class="card stack" aria-labelledby="kedb-linked-heading">
    <h2 id="kedb-linked-heading">Linked known error workarounds</h2>
    <ul>
      {#each found.linked_known_errors as ke (ke.case_id)}
        <li>
          <a href="/cases/{ke.case_id}">
            <strong>Case {ke.case_number}: {ke.subject}</strong>
          </a>
          <p>{ke.workaround}</p>
        </li>
      {/each}
    </ul>
  </section>
{/if}

{#if found.can_work && found.kind === "problem"}
  <section class="card stack" aria-labelledby="kedb-heading">
    <h2 id="kedb-heading">Known Error Database (KEDB) &amp; bulk update</h2>
    {#if workaroundStatus}<p role="status">{workaroundStatus}</p>{/if}
    <form onsubmit={saveWorkaround} class="stack">
      <label>
        <input type="checkbox" bind:checked={knownErrorFlag} />
        Flag as Known Error (surfaces approved workaround on linked incidents)
      </label>
      <label class="field">
        Approved workaround
        <textarea
          rows="2"
          bind:value={workaroundText}
          required={knownErrorFlag}
          maxlength="4000"></textarea>
      </label>
      <div>
        <button type="submit" class="button" disabled={busy}>
          Save workaround
        </button>
      </div>
    </form>
    {#if broadcastStatus}<p role="status">{broadcastStatus}</p>{/if}
    <form onsubmit={sendBroadcast} class="stack">
      <label class="field">
        Broadcast update to linked incidents
        <textarea rows="2" bind:value={broadcastBody} required maxlength="10000"
        ></textarea>
      </label>
      <label>
        <input type="checkbox" bind:checked={broadcastResolveChildren} />
        Also resolve eligible linked incidents
      </label>
      <div>
        <button type="submit" class="button" disabled={busy}>
          Broadcast to linked incidents
        </button>
      </div>
    </form>
  </section>
{/if}

{#if found.can_work && found.kind === "incident"}
  <section class="card stack" aria-labelledby="major-incident-heading">
    <div class="row">
      <h2 id="major-incident-heading">Major incident</h2>
      <button
        type="button"
        class="button"
        disabled={busy}
        onclick={() =>
          send("", "PATCH", { major_incident: !found.major_incident })}
      >
        {found.major_incident
          ? "Clear major incident"
          : "Declare major incident"}
      </button>
    </div>
    {#if broadcastStatus}<p role="status">{broadcastStatus}</p>{/if}
    {#if found.major_incident}
      <form onsubmit={sendBroadcast} class="stack">
        <label class="field">
          Broadcast update to linked child cases
          <textarea
            rows="2"
            bind:value={broadcastBody}
            required
            maxlength="10000"></textarea>
        </label>
        <label>
          <input type="checkbox" bind:checked={broadcastResolveChildren} />
          Also resolve eligible linked child cases
        </label>
        <div>
          <button type="submit" class="button" disabled={busy}>
            Broadcast update
          </button>
        </div>
      </form>
    {/if}
  </section>
{/if}

{#if found.can_work && (found.kind === "change" || found.kind === "incident")}
  <section class="card stack" aria-labelledby="hazard-heading">
    <h2 id="hazard-heading">Operational safety &amp; hazard assessment</h2>
    {#if hazardStatus}<p role="status">{hazardStatus}</p>{/if}
    <form onsubmit={saveHazard} class="stack">
      <div class="row">
        <label class="field">
          Likelihood (1–5)
          <select bind:value={hazardLikelihood}>
            {#each ["1", "2", "3", "4", "5"] as n (n)}
              <option value={n}>{n}</option>
            {/each}
          </select>
        </label>
        <label class="field">
          Severity (1–5)
          <select bind:value={hazardSeverity}>
            {#each ["1", "2", "3", "4", "5"] as n (n)}
              <option value={n}>{n}</option>
            {/each}
          </select>
        </label>
        <p class="muted">
          Score: <strong>{hazardScore}/25 ({hazardBand(hazardScore)})</strong>
        </p>
      </div>
      <label class="field">
        Safety impact &amp; mitigations (optional)
        <textarea rows="2" bind:value={hazardSummary} maxlength="2000"
        ></textarea>
      </label>
      <div>
        <button type="submit" class="button" disabled={busy}>
          Save hazard assessment
        </button>
      </div>
    </form>
  </section>
{/if}

{#if found.can_work && found.kind === "change"}
  <section class="card stack" aria-labelledby="change-schedule-heading">
    <h2 id="change-schedule-heading">Change schedule &amp; conflicts</h2>
    <form onsubmit={saveChangeSchedule} class="stack">
      <div class="row">
        <label class="field">
          Change type
          <select bind:value={changeType}>
            <option value="standard">Standard</option>
            <option value="normal">Normal</option>
            <option value="emergency">Emergency</option>
          </select>
        </label>
        <label class="field">
          Planned start (UTC)
          <input type="datetime-local" required bind:value={plannedStart} />
        </label>
        <label class="field">
          Planned end (UTC)
          <input type="datetime-local" required bind:value={plannedEnd} />
        </label>
      </div>
      <div>
        <button type="submit" class="button" disabled={busy}>
          Save change window
        </button>
      </div>
    </form>
    {#if scheduleResult}
      <p role="status">
        Change window saved ({words(scheduleResult.change_type)}):
        {scheduleResult.conflicts.freezes.length} freeze conflict(s),
        {scheduleResult.conflicts.asset_overlaps.length +
          scheduleResult.conflicts.hidden_asset_overlaps} shared-asset overlap(s).
        {#if scheduleResult.conflicts.hidden_asset_overlaps > 0}
          {scheduleResult.conflicts.hidden_asset_overlaps} of them are changes you
          cannot see, so they are not listed.
        {/if}
      </p>
      {#if scheduleResult.conflicts.freezes.length > 0}
        <ul>
          {#each scheduleResult.conflicts.freezes as f (f.id)}
            <li>
              <strong>Freeze conflict:</strong>
              {f.name} ({dateTime(f.starts_at)} – {dateTime(f.ends_at)})
            </li>
          {/each}
        </ul>
      {/if}
      {#if scheduleResult.conflicts.asset_overlaps.length > 0}
        <ul>
          {#each scheduleResult.conflicts.asset_overlaps as o (`${o.case_id}-${o.asset_tag}`)}
            <li>
              <strong>Asset overlap ({o.asset_tag}):</strong>
              <a href="/cases/{o.case_id}">Case {o.case_number}: {o.subject}</a>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </section>
{/if}

{#if found.can_work && (found.status === "resolved" || found.status === "closed")}
  <section class="card stack" aria-labelledby="resolution-actions-heading">
    <h2 id="resolution-actions-heading">Post-resolution actions</h2>
    <div class="row">
      <button
        type="button"
        class="button"
        disabled={busy}
        onclick={draftKbFromResolution}
      >
        Draft KB article from resolution
      </button>
    </div>
    {#if draftNotice}
      <p role="status">
        {draftNotice} <a href="/knowledge">Review in Knowledge Base</a>.
      </p>
    {/if}
    {#if found.major_incident}
      <h3>Post-Incident Review (PIR)</h3>
      {#if pirResult}
        <p role="status">
          PIR initiated
          {#if pirResult.pir_case_id && pirResult.pir_case_number}
            — <a href="/cases/{pirResult.pir_case_id}">
              Case {pirResult.pir_case_number}
            </a>
          {/if}
          {#if pirResult.steps_added > 0}
            ({pirResult.steps_added} runbook step(s) attached)
          {/if}.
        </p>
      {/if}
      <form onsubmit={initiatePir} class="row">
        <label class="field">
          PIR catalogue item (optional)
          <select bind:value={pirCatalogue}>
            <option value="">None</option>
            {#each data.catalogue as item (item.key)}
              <option value={item.key}>{item.name}</option>
            {/each}
          </select>
        </label>
        <label class="field">
          PIR runbook (optional)
          <select bind:value={pirRunbook}>
            <option value="">None</option>
            {#each data.runbooks as rb (rb.id)}
              <option value={rb.key}>{rb.title}</option>
            {/each}
          </select>
        </label>
        <button
          type="submit"
          class="button"
          disabled={busy || (!pirCatalogue && !pirRunbook)}
        >
          Initiate PIR
        </button>
      </form>
    {/if}
  </section>
{/if}

<StepList label="Case progress" class="chevron-steps">
  {#each stages as stage (stage.key)}
    <StepListItem
      status={stage.state}
      current={stage.state === "in-progress" || stage.state === "error"}
      class="chevron-step stage-{stage.state}"
    >
      <span class="stage-label">{stage.label}</span>
      {#if stage.key === "new" && found.created_at}
        <span class="stage-time">{dateTime(found.created_at)}</span>
      {/if}
    </StepListItem>
  {/each}
</StepList>

<nav aria-label="Case sections" class="section-tabs">
  <a href="#progress-heading" class="section-tab active">Progress</a>
  <a href="#tasks-heading" class="section-tab">Tasks</a>
  {#if found.assets.length > 0 || found.can_work}
    <a href="#assets-heading" class="section-tab">Related Assets</a>
  {/if}
  {#if fields.length > 0}
    <a href="#fields-heading" class="section-tab">Additional Fields</a>
  {/if}
  {#if canInspectAccess}
    <a href="#access-panel" class="section-tab">Access &amp; Log</a>
  {/if}
</nav>

<ErrorNotice message={problem} />

{#if found.restricted && !found.can_work && found.requester === undefined}
  <p class="card">
    This is a restricted case. You can see only the tasks of your department,
    not its details or comments.
  </p>
{/if}

<dl>
  <dt>Status</dt>
  <dd>{words(found.status)}</dd>
  <dt>Priority</dt>
  <dd>{words(found.priority)}</dd>
  <dt>Department</dt>
  <dd>{found.department}{found.restricted ? " (restricted)" : ""}</dd>
  {#if found.catalogue_name}<dt>Request type</dt>
    <dd>{found.catalogue_name}</dd>{/if}
  {#if found.requester}<dt>Requester</dt>
    <dd>{found.requester}</dd>{/if}
  {#if found.assignee}<dt>Assignee</dt>
    <dd>{found.assignee}</dd>{/if}
  {#if found.queue}<dt>Queue</dt>
    <dd>{found.queue}</dd>{/if}
  {#if found.channel}<dt>Received by</dt>
    <dd>{found.channel}</dd>{/if}
  {#if found.created_at}<dt>Raised</dt>
    <dd>{dateTime(found.created_at)}</dd>{/if}
  {#if found.response_due}<dt>Respond by</dt>
    <dd>{dateTime(found.response_due)}</dd>{/if}
  {#if found.resolve_due}<dt>Resolve by</dt>
    <dd>{dateTime(found.resolve_due)}</dd>{/if}
</dl>

{#if found.status === "waiting" && found.resolve_due}
  <p>
    The clock stops while the case waits. The times above move on when work
    resumes.
  </p>
{/if}

{#if canInspectAccess}
  <details id="access-panel" class="card" ontoggle={loadAccess}>
    <summary>Who can see this case</summary>
    {#if accessLoading}
      <p>Checking access rules…</p>
    {:else if accessProblem}
      <ErrorNotice message={accessProblem} />
    {:else if accessReport}
      <ul>
        <li>
          Owning department <strong>{accessReport.department}</strong>: full
          access and may work the case.
        </li>
        <li>
          Requester <strong>{accessReport.requester}</strong>: everything except
          internal notes.
        </li>
        <li>
          Administrators outside {accessReport.department}: {accessReport.administrators_see
            ? "read-only access."
            : "no access (restricted department)."}
        </li>
        {#each accessReport.task_departments as entry (entry.department)}
          <li>
            Task department <strong>{entry.department}</strong>: {entry.scope ===
            "tasks_only"
              ? "heading and own tasks only (restricted)."
              : "read-only access."}
          </li>
        {/each}
        {#each accessReport.active_approval_cover as cover (`${cover.department}-${cover.approver}-${cover.deputy}`)}
          <li>
            Active approval cover: <strong>{cover.deputy}</strong> covers
            <strong>{cover.approver}</strong> in {cover.department} until
            {dateTime(cover.ends_at)}.
          </li>
        {/each}
      </ul>
    {/if}
  </details>
{/if}

{#if found.description}
  <h2 id="progress-heading">Details</h2>
  <article class="card activity-card">
    <div class="activity-head">
      <Avatar alt={found.requester ?? "Requester"} class="actor-avatar">
        <AvatarText>{initials(found.requester)}</AvatarText>
      </Avatar>
      <div>
        <strong>{found.requester ?? "Requester"}</strong>
        <span class="activity-meta">
          Opened{found.created_at ? ` · ${dateTime(found.created_at)}` : ""}
        </span>
      </div>
      <StatusTag class="meta-pill status-pill">{words(found.status)}</StatusTag>
    </div>
    <pre>{found.description}</pre>
  </article>
{:else}
  <span id="progress-heading"></span>
{/if}
{#if fields.length > 0}
  <h2 id="fields-heading">Form answers</h2>
  <dl>
    {#each fields as [key, value] (key)}
      <dt>{words(key)}</dt>
      <dd>
        {typeof value === "boolean" ? (value ? "Yes" : "No") : String(value)}
      </dd>
    {/each}
  </dl>
{/if}

{#if choices.length > 0}
  <h2>Change status</h2>
  <form onsubmit={changeStatus} class="row">
    <label class="field">
      New status
      <select bind:value={next} required>
        <option value="">Choose one</option>
        {#each choices as status (status)}<option value={status}>
            {words(status)}
          </option>{/each}
      </select>
    </label>
    <button type="submit" class="button" disabled={busy}>Change status</button>
  </form>
{/if}

{#if me && found.requester === me.sub && (found.status === "resolved" || found.status === "closed")}
  <h2>Satisfaction</h2>
  {#if found.satisfaction_rated || ratedNow}
    <p role="status">Thank you for rating this case.</p>
  {:else}
    <form onsubmit={submitRating} class="row">
      <label class="field">
        How satisfied were you with the outcome?
        <select bind:value={rating}>
          <option value="5">5 — Very satisfied</option>
          <option value="4">4 — Satisfied</option>
          <option value="3">3 — Neutral</option>
          <option value="2">2 — Dissatisfied</option>
          <option value="1">1 — Very dissatisfied</option>
        </select>
      </label>
      <button type="submit" class="button" disabled={busy}>
        Submit rating
      </button>
    </form>
  {/if}
{/if}

{#if found.can_work}
  <h2 id="assignment-heading">Assignment</h2>
  <form onsubmit={assign} class="row">
    <label class="field">
      Assignee (user id; empty for nobody)
      <input bind:value={assignee} list="assignee-users" maxlength="200" />
    </label>
    <datalist id="assignee-users">
      {#each data.users as user (user.user_name)}
        <option value={user.user_name}>
          {user.display_name || user.user_name}
        </option>
      {/each}
    </datalist>
    {#if me && assignee !== me.sub}
      <button type="button" class="button" onclick={() => (assignee = me.sub)}>
        Assign to me
      </button>
    {/if}
    {#if canReprioritise(found.status)}
      <label class="field">
        Priority
        <select bind:value={priority}>
          {#each priorities as level (level)}
            <option value={level}>{words(level)}</option>
          {/each}
        </select>
      </label>
    {/if}
    <button type="submit" class="button" disabled={busy || !change}>
      Save assignment
    </button>
  </form>
{/if}

{#if me?.admin && found.can_work && found.legal_hold !== undefined}
  <h2>Case retention</h2>
  {#if found.legal_hold}
    <p role="status">
      A legal hold protects this case, its links and its attached assets from
      removal.
    </p>
    <button
      class="button"
      type="button"
      disabled={busy}
      onclick={() => setHold(false)}
    >
      Release legal hold
    </button>
  {:else}
    <button
      class="button"
      type="button"
      disabled={busy}
      onclick={() => setHold(true)}
    >
      Place legal hold
    </button>
    {#if canRequestErasure(found)}
      <details>
        <summary>Erase this case</summary>
        <p>
          This permanently removes the request, tasks, comments, mail, links and
          notifications. The audit log remains. A linked hold or pending email
          blocks erasure.
        </p>
        <form class="row" onsubmit={erase}>
          <label class="field">
            Type {found.number} to confirm erasure
            <input
              required
              autocomplete="off"
              inputmode="numeric"
              bind:value={confirmation}
            />
          </label>
          <button
            type="submit"
            class="button"
            disabled={busy || confirmation !== String(found.number)}
          >
            Permanently erase case {found.number}
          </button>
        </form>
      </details>
    {/if}
  {/if}
{/if}

<h2 id="tasks-heading">Tasks</h2>
{#each found.tasks as task (task.key)}
  <section class="card" aria-labelledby="task-{task.key}">
    <h3 id="task-{task.key}">{task.title}</h3>
    <p>
      {task.kind === "approval" ? "Approval" : "Work"} by {task.department}.
      State: {words(task.state)}.
      {#if task.paused}Deadline paused.{:else if task.due_at}Due {dateTime(
          task.due_at,
        )}.{/if}
      {#if task.approver}
        Named approver is {task.approver}.
        {#if task.can_decide && task.approver !== me?.sub}You can decide on
          their behalf.{/if}
      {/if}
      {#if task.quorum && task.quorum > 1}
        Quorum: {task.approvals_count ?? 0} of {task.quorum} approvals recorded.
        {#if task.approvers && task.approvers.length > 0}
          Pool: {task.approvers.join(", ")}.
        {/if}
      {/if}
      {#if task.completed_by}Completed by {task.completed_by}.{/if}
    </p>
    {#if task.note}<pre>{task.note}</pre>{/if}
    {#if me}
      {const decisions = $derived(taskDecisions(task, found.requester, me))}
      {#if decisions.length > 0}
        <div class="row">
          <label class="field">
            Note for {task.title} (optional)
            <input bind:value={notes[task.key]} />
          </label>
          {#each decisions as decision (decision)}
            <button
              type="button"
              class="button"
              disabled={busy}
              onclick={() => decide(task, decision)}
            >
              {decisionWords[decision]}: {task.title}
            </button>
          {/each}
        </div>
      {/if}
    {/if}
  </section>
{:else}
  <p>This case has no tasks.</p>
{/each}

{#if found.can_work && data.runbooks.length > 0 && !["closed", "rejected", "cancelled"].includes(found.status)}
  {#if runbookNotice}<p role="status">{runbookNotice}</p>{/if}
  <form onsubmit={applyRunbook} class="row">
    <label class="field">
      Operational runbook
      <select bind:value={selectedRunbook} required>
        <option value="">Choose a runbook</option>
        {#each data.runbooks as rb (rb.id)}
          <option value={rb.key}>{rb.title} ({rb.department})</option>
        {/each}
      </select>
    </label>
    <button type="submit" class="button" disabled={busy}>Apply runbook</button>
  </form>
{/if}

{#if found.assets.length > 0 || found.can_work}
  <h2 id="assets-heading">Assets</h2>
  <ul>
    {#each found.assets as asset (asset.id)}<li>
        {asset.tag}: {asset.name} ({asset.kind})
        {#if asset.site || asset.building}
          — {[asset.site, asset.building].filter(Boolean).join(" / ")}
        {/if}
        {#if asset.maintenance_window}
          · Window: {asset.maintenance_window}
        {/if}
        {#if asset.access_clearance}
          · Clearance: {asset.access_clearance}
        {/if}
        {#if canRemove}
          <button
            type="button"
            class="button"
            disabled={busy}
            aria-label={`Detach ${asset.tag}`}
            onclick={() =>
              remove(
                `/assets/${asset.id}`,
                `Detach ${asset.tag} from case ${found.number}? It will remain in the asset register.`,
              )}
          >
            Detach
          </button>
        {/if}
      </li>{:else}<li>No assets attached.</li>{/each}
  </ul>
{/if}
{#if found.can_work}
  <form onsubmit={attach} class="row">
    <label class="field">
      Asset tag
      <input bind:value={tag} list="asset-tags" required />
    </label>
    <datalist id="asset-tags">
      {#each data.assets as asset (asset.id)}
        <option value={asset.tag}>{asset.name}</option>
      {/each}
    </datalist>
    <button type="submit" class="button" disabled={busy}>Attach asset</button>
  </form>
{/if}

{#if found.links.length > 0 || found.can_work}
  <h2>Linked cases</h2>
  <ul>
    {#each found.links as entry (`${entry.from_case}-${entry.to_case}-${entry.relation}`)}
      {const view = $derived(linkView(entry, found.id))}
      <li>
        {view.before}
        <a href="/cases/{view.other}">{view.label}</a>
        {view.after}
        {#if canRemove && view.removePath}
          <button
            type="button"
            class="button"
            disabled={busy}
            aria-label={`Remove link to ${view.label} (${RELATIONS[entry.relation]})`}
            onclick={() =>
              remove(
                view.removePath,
                `Remove the link “Case ${found.number} ${RELATIONS[entry.relation]} ${view.label}”? Both cases will remain.`,
              )}
          >
            Remove link
          </button>
        {/if}
      </li>
    {:else}
      <li>No linked cases.</li>
    {/each}
  </ul>
{/if}
{#if found.can_work && others.length > 0}
  <form onsubmit={link} class="row">
    <label class="field">
      This case
      <select bind:value={relation}>
        {#each relations as [value, text] (value)}
          <option {value}>{text}</option>
        {/each}
      </select>
    </label>
    <label class="field">
      Other case
      <select bind:value={other} required>
        <option value="">Choose one</option>
        {#each others as c (c.id)}
          <option value={c.id}>{c.number}: {c.subject}</option>
        {/each}
      </select>
    </label>
    <button type="submit" class="button" disabled={busy}>Link case</button>
  </form>
{/if}

{#if found.can_work && data.catalogue.length > 0}
  <h3>Spawn sub-case</h3>
  {#if subCreated}
    <p role="status">
      Sub-case <a href="/cases/{subCreated.id}">Case {subCreated.number}</a>
      created and linked.
    </p>
  {/if}
  <form onsubmit={spawnSubcase} class="row">
    <label class="field">
      Sub-case service
      <select bind:value={subCatalogue} required>
        <option value="">Choose one</option>
        {#each data.catalogue as item (item.key)}
          <option value={item.key}>{item.name} ({item.department})</option>
        {/each}
      </select>
    </label>
    <label class="field">
      Sub-case subject
      <input bind:value={subSubject} required maxlength="200" />
    </label>
    <button type="submit" class="button" disabled={busy}>Spawn sub-case</button>
  </form>
{/if}

{#if me && canComment(found, me)}
  <h2 id="comments-heading">Comments</h2>
  {#each found.comments as entry (entry.id)}
    <article class="card activity-card">
      <div class="activity-head">
        <Avatar alt={entry.author} class="actor-avatar">
          <AvatarText>{initials(entry.author)}</AvatarText>
        </Avatar>
        <div>
          <strong>{entry.author}</strong>
          <span class="activity-meta">{dateTime(entry.created_at)}</span>
        </div>
        {#if entry.internal}<em class="internal-tag">(internal note)</em>{/if}
      </div>
      <pre>{entry.body}</pre>
    </article>
  {:else}
    <p>No comments yet.</p>
  {/each}
  {#if emailQueued}
    <p role="status">Comment added and email queued for delivery.</p>
  {/if}
  <form onsubmit={comment} class="stack">
    {#if found.can_work && (departmentMacros.length > 0 || data.users.length > 0)}
      <div class="row">
        {#if departmentMacros.length > 0}
          <label class="field">
            Canned response
            <select bind:value={selectedMacro}>
              <option value="">Choose a macro</option>
              {#each departmentMacros as macro (macro.id)}
                <option value={macro.id}>{macro.name}</option>
              {/each}
            </select>
          </label>
          <button
            type="button"
            class="button"
            disabled={!selectedMacro}
            onclick={applyMacro}
          >
            Insert macro
          </button>
        {/if}
        {#if data.users.length > 0}
          <label class="field">
            Mention colleague
            <select bind:value={mentionUser}>
              <option value="">Choose a colleague</option>
              {#each data.users as u (u.user_name)}
                <option value={u.user_name}>
                  {u.display_name || u.user_name} (@{u.user_name})
                </option>
              {/each}
            </select>
          </label>
          <button
            type="button"
            class="button"
            disabled={!mentionUser}
            onclick={insertMention}
          >
            Insert @mention
          </button>
        {/if}
      </div>
    {/if}
    <label for="comment">Add a comment</label>
    <textarea id="comment" rows="3" required bind:value={body}></textarea>
    {#if found.can_work}
      <label>
        <input
          type="checkbox"
          bind:checked={internal}
          onchange={() => (emailReply = false)}
        />
        Internal note, hidden from the requester
      </label>
      {#if found.can_email}
        <label>
          <input
            type="checkbox"
            bind:checked={emailReply}
            disabled={internal}
          />
          Email this comment to the requester
        </label>
      {/if}
    {/if}
    <div class="row">
      <button type="submit" class="button primary" disabled={busy}>
        {emailReply && !internal
          ? "Add comment and queue email"
          : "Add comment"}
      </button>
      {#if canQuickResolve}
        <button
          type="button"
          class="button"
          disabled={busy || !body.trim() || internal}
          onclick={resolveWithNote}
        >
          Resolve with note
        </button>
      {/if}
    </div>
  </form>
{:else if found.comments.length > 0}
  <h2>Comments</h2>
  {#each found.comments as entry (entry.id)}
    <article class="card">
      <p>
        <strong>{entry.author}</strong>{entry.internal
          ? " (internal note)"
          : ""}
      </p>
      <pre>{entry.body}</pre>
    </article>
  {/each}
{/if}

{#if found.can_work}
  <details class="card" ontoggle={loadTriage}>
    <summary>Similar cases &amp; suggestions (local)</summary>
    <div class="stack">
      <p class="muted">
        PostgreSQL full-text ranking over visible cases and published articles
        only. No external AI call; restricted cases and internal notes are never
        included.
      </p>
      {#if triageLoading}
        <p class="muted">Searching similar cases…</p>
      {:else if triageData}
        {#if triageData.suggested_catalogue}
          <p>
            Suggested service:
            <strong>{triageData.suggested_catalogue.name}</strong>
            ({triageData.suggested_catalogue.department},
            {words(triageData.suggested_catalogue.kind)})
          </p>
        {/if}
        {#if triageData.suggested_articles.length > 0}
          <h3>Relevant knowledge articles</h3>
          <ul>
            {#each triageData.suggested_articles as a (a.id)}
              <li><a href="/knowledge">{a.title}</a></li>
            {/each}
          </ul>
        {/if}
        <h3>Similar visible cases</h3>
        {#if triageData.similar_cases.length > 0}
          <ul>
            {#each triageData.similar_cases as sc (sc.id)}
              <li>
                <a href="/cases/{sc.id}">Case {sc.number}: {sc.subject}</a>
                ({words(sc.status)}, {words(sc.priority)})
                {#if sc.latest_public_note}
                  — Latest public note: {sc.latest_public_note}
                {/if}
              </li>
            {/each}
          </ul>
        {:else}
          <p class="muted">No similar visible cases found.</p>
        {/if}
        {#if triageData.semantic_enabled}
          <h3>Similar wording</h3>
          <p class="muted">
            Cases whose words resemble this one. It compares words, not meaning:
            a duplicate put differently is missed, and unrelated cases that
            share common phrases can appear.
          </p>
          {#if triageData.semantic_duplicates.length > 0}
            <ul>
              {#each triageData.semantic_duplicates as duplicate (duplicate.id)}
                <li>
                  <a href="/cases/{duplicate.id}">
                    Case {duplicate.number}: {duplicate.subject}
                  </a>
                  ({words(duplicate.status)}, {words(duplicate.priority)})
                </li>
              {/each}
            </ul>
          {:else}
            <p class="muted">No case with similar wording.</p>
          {/if}
        {/if}
      {/if}
    </div>
  </details>
{/if}

{#if found.can_work || (me && found.requester === me.sub)}
  <details class="card" ontoggle={loadAttachments}>
    <summary>Attachments</summary>
    <div class="stack">
      <p class="muted">
        Allowed types: PDF, PNG, JPEG, WebP, plain text, CSV, DOCX, XLSX (up to
        1,499,000 bytes). Checked against the allowed types and the file's first
        bytes. A malware scan runs only where one is set up: each file says what
        it got.
      </p>
      {#if attachmentNotice}<p role="status">{attachmentNotice}</p>{/if}
      {#if attachmentsLoading}
        <p class="muted">Loading attachments…</p>
      {:else if attachments && attachments.length > 0}
        <ul>
          {#each attachments as att (att.id)}
            <li>
              <a
                href="/api/proxy/api/attachments/{att.id}"
                download={att.filename}
              >
                {att.filename}
              </a>
              ({att.content_type}, {att.size_bytes} bytes, {att.scan_status ===
              "unscanned"
                ? "not scanned for malware"
                : `scan: ${att.scan_status}`})
              {#if me?.admin && found.can_work}
                <button
                  type="button"
                  class="button"
                  disabled={busy}
                  aria-label="Delete attachment {att.filename}"
                  onclick={() => removeAttachment(att.id, att.filename)}
                >
                  Delete
                </button>
              {/if}
            </li>
          {/each}
        </ul>
      {:else if attachments}
        <p class="muted">No attachments yet.</p>
      {/if}
      <form onsubmit={uploadAttachment} class="row">
        <label class="field">
          Attach file
          <input
            type="file"
            accept=".pdf,.png,.jpg,.jpeg,.webp,.txt,.csv,.docx,.xlsx"
            onchange={onAttachmentSelected}
          />
        </label>
        <button type="submit" class="button" disabled={busy || !attachmentFile}>
          Upload attachment
        </button>
      </form>
    </div>
  </details>
{/if}

{#if found.can_work}
  <details class="card" ontoggle={loadAiActions}>
    <summary>AI assist &amp; guardrailed actions (opt-in)</summary>
    <div class="stack">
      <p class="muted">
        Uses only the tenant's opt-in AI policy. Internal staff notes are never
        sent; restricted cases stay excluded unless explicitly opted in. Every
        agentic action requires human approval.
      </p>
      {#if aiNotice}<p role="status">{aiNotice}</p>{/if}
      <form onsubmit={runAiAssist} class="row">
        <label class="field">
          Assistance mode
          <select bind:value={aiMode}>
            <option value="summary">Summarise case</option>
            <option value="triage">Suggest triage</option>
            <option value="draft_reply">Draft public reply</option>
            <option value="draft_kb">Draft KB article</option>
          </select>
        </label>
        <button type="submit" class="button" disabled={busy}>
          Run AI assist
        </button>
      </form>
      {#if aiOutput}
        <div class="card">
          <strong>AI draft output</strong>
          {#if aiTruncated}
            <p role="status" class="field-error">
              <strong>Warning:</strong> This output is cut off: the model reached
              its length limit. Do not use it as a finished answer.
            </p>
          {/if}
          <pre>{aiOutput}</pre>
        </div>
      {/if}

      <h3>Guardrailed action proposals</h3>
      {#if aiLoading}
        <p class="muted">Loading proposals…</p>
      {:else if aiActions && aiActions.length > 0}
        <ul>
          {#each aiActions as act (act.id)}
            <li>
              <strong>{words(act.tool)}</strong> — {words(act.status)}
              {#if act.rationale}({act.rationale}){/if}
              {#if act.status === "pending"}
                {#if act.proposed_by === me?.sub}
                  <span class="muted">
                    You proposed this, so a colleague must approve it.
                  </span>
                {:else}
                  <button
                    type="button"
                    class="button primary"
                    disabled={busy}
                    onclick={() => decideAiAction(act.id, "approve")}
                  >
                    Approve {words(act.tool)}
                  </button>
                {/if}
                <button
                  type="button"
                  class="button"
                  disabled={busy}
                  onclick={() => decideAiAction(act.id, "reject")}
                >
                  Reject {words(act.tool)}
                </button>
              {/if}
            </li>
          {/each}
        </ul>
      {:else if aiActions}
        <p class="muted">No AI action proposals on this case.</p>
      {/if}

      <form onsubmit={proposeAiAction} class="stack">
        <div class="row">
          <label class="field">
            Allow-listed tool
            <select bind:value={aiTool}>
              <option value="set_priority">Adjust urgency level</option>
              <option value="comment_draft">Add internal comment draft</option>
              <option value="draft_kb">Draft unpublished KB article</option>
            </select>
          </label>
          {#if aiTool === "set_priority"}
            <label class="field">
              Proposed urgency level
              <select bind:value={aiPriorityArg}>
                {#each priorities as p (p)}
                  <option value={p}>{words(p)}</option>
                {/each}
              </select>
            </label>
          {/if}
          {#if aiTool === "draft_kb"}
            <label class="field">
              Draft article title
              <input required bind:value={aiTitleArg} />
            </label>
          {/if}
        </div>
        {#if aiTool === "comment_draft" || aiTool === "draft_kb"}
          <label class="field">
            Draft content
            <textarea rows="2" required bind:value={aiTextArg}></textarea>
          </label>
        {/if}
        <label class="field">
          Rationale (optional)
          <input bind:value={aiRationale} />
        </label>
        <div>
          <button type="submit" class="button" disabled={busy}>
            Propose guardrailed action
          </button>
        </div>
      </form>
    </div>
  </details>
{/if}

{#if found.can_work}
  <details class="card" ontoggle={loadFederation}>
    <summary>Cross-entity federation</summary>
    <div class="stack">
      <p class="muted">
        Broker this case with an allow-listed partner tenant using signed
        envelopes. Internal notes are never included.
      </p>
      {#if fedNotice}<p role="status">{fedNotice}</p>{/if}
      {#if fedLoading}
        <p class="muted">Loading federation links...</p>
      {:else if fedLinks && fedLinks.length > 0}
        <ul>
          {#each fedLinks as link (link.id)}
            <li>
              <strong>{link.peer_name}</strong> ({link.remote_tenant}) — {link.direction},
              {words(link.mode)}, remote status: {words(link.remote_status)}
            </li>
          {/each}
        </ul>
      {/if}
      <form onsubmit={federateNow} class="stack">
        <div class="row">
          <label class="field">
            Peer key
            <input required bind:value={fedPeerKey} placeholder="central-it" />
          </label>
          <label class="field">
            Mode
            <select bind:value={fedMode}>
              <option value="co_own">Co-own</option>
              <option value="warm_transfer">
                Warm transfer (pauses local SLA)
              </option>
              <option value="child">Linked child case</option>
            </select>
          </label>
        </div>
        <label class="field">
          Public handoff note (optional)
          <input bind:value={fedNote} />
        </label>
        {#if found.restricted}
          <label>
            <input type="checkbox" bind:checked={fedConfirmRestricted} />
            Confirm federating this restricted case (internal notes remain excluded)
          </label>
        {/if}
        <div>
          <button type="submit" class="button" disabled={busy}>
            Create signed federation envelope
          </button>
        </div>
      </form>
    </div>
  </details>
{/if}
