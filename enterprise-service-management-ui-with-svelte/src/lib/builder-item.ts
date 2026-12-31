// An existing catalogue item as the editor holds it.

import { conditionDraft, type ItemDraft } from "./builder.js";
import type { CatalogueItem } from "./api/types.js";

export const itemDraft = (item: CatalogueItem): ItemDraft => ({
  key: item.key,
  name: item.name,
  department: item.department,
  description: item.description,
  secondary_name: item.secondary_name ?? "",
  secondary_description: item.secondary_description ?? "",
  translated: (["secondary_name", "secondary_description"] as const).filter(
    (field) => item[field],
  ),
  kind: item.kind,
  workflow_key: item.workflow_key ?? "",
  priority: item.priority,
  active: item.active,
  form: item.form.map((f) => ({
    key: f.key,
    label: f.label,
    kind: f.kind,
    required: f.required ?? false,
    options: (f.options ?? []).join("\n"),
    when: (f.when ?? []).map(conditionDraft),
  })),
  routing: item.routing.map((r) => ({
    when: (r.when ?? []).map(conditionDraft),
    queue: r.queue ?? "",
    priority: r.priority ?? "",
  })),
});
