import { person, space, world } from "@lorebay/ui/story-data";
import { routePath } from "../routes";
import type { AuditEvent, AuditFilters } from "../views/people/audit-log/model";
import { weeklyReport } from "./account";
import { requiredFixture } from "./required-fixture";

export const auditViewer = requiredFixture(person("jordan"), "Jordan Ellis");
const priya = {
  ...requiredFixture(person("priya"), "Priya Nair"),
  former: true,
};
const dana = requiredFixture(person("dana"), "Dana Brooks");
const quill = requiredFixture(
  world.agents.find(({ id }) => id === "quill"),
  "Quill",
);
export const auditNamespace = {
  id: world.org.slug,
  slug: world.org.slug,
  name: world.org.name,
};
const crew = requiredFixture(space("crew"), "Crew launch");
const ops = requiredFixture(space("ops"), "Ops & support");
const refundTask = requiredFixture(
  world.tasks.find(({ key }) => key === "T-41"),
  "Refunds batch task",
);
const refundPolicy = requiredFixture(
  world.knowledge.find(({ id }) => id === "refund-policy"),
  "Refund policy",
);
const events = [
  {
    event_id: "role",
    occurred_at: "2026-11-30T10:02:00Z",
    kind: "role",
    actor: { kind: "person", person: auditViewer },
    action: "Changed a role",
    target: {
      kind: "person",
      person: dana,
      href: routePath("member", {
        namespace: world.org.slug,
        username: dana.id,
      }),
    },
  },
  {
    event_id: "join",
    occurred_at: "2026-11-06T09:40:00Z",
    kind: "space",
    actor: { kind: "agent", agent: { ...quill, sponsor: priya } },
    action: "Joined a space",
    target: { kind: "object", label: crew.name },
  },
  {
    event_id: "task",
    occurred_at: "2026-11-29T17:11:00Z",
    kind: "task",
    actor: {
      kind: "token",
      person: dana,
      token: { id: weeklyReport.id, name: weeklyReport.name },
    },
    action: "Created a task",
    target: { kind: "object", label: `${refundTask.key} ${refundTask.title}` },
  },
  {
    event_id: "retention",
    occurred_at: "2026-11-12T16:10:00Z",
    kind: "retention",
    actor: { kind: "lorebay" },
    action: "Applied a retention change",
    target: { kind: "object", label: "Audit log" },
  },
  {
    event_id: "removed",
    occurred_at: "2026-11-12T16:00:00Z",
    kind: "member",
    actor: { kind: "person", person: auditViewer },
    action: "Removed a person",
    target: { kind: "person", person: priya },
  },
  {
    event_id: "older-access",
    occurred_at: "2026-10-25T10:02:00Z",
    kind: "space",
    actor: { kind: "person", person: auditViewer },
    action: "Changed access in an older month",
    target: { kind: "object", label: ops.name },
  },
] satisfies AuditEvent[];
const lark = requiredFixture(
  world.agents.find(({ id }) => id === "lark"),
  "Lark",
);
const elena = requiredFixture(person("elena"), "Elena Ortiz");
export const auditLastThirtyDays = {
  from: "2026-11-01",
  to: "2026-11-30",
  preset: "last-30-days",
} satisfies NonNullable<AuditFilters["range"]>;
export const auditPrivateEvents: readonly Pick<
  AuditEvent,
  "actor" | "occurred_at" | "kind"
>[] = [
  {
    actor: { kind: "agent", agent: { ...quill, sponsor: priya } },
    occurred_at: "2026-11-10T10:00:00Z",
    kind: "space",
  },
  {
    actor: { kind: "person", person: auditViewer },
    occurred_at: "2026-11-20T10:00:00Z",
    kind: "role",
  },
  {
    actor: { kind: "person", person: dana },
    occurred_at: "2026-11-12T10:00:00Z",
    kind: "space",
  },
  {
    actor: { kind: "person", person: priya },
    occurred_at: "2026-10-25T10:00:00Z",
    kind: "task",
  },
];
const recentAgentEvents: AuditEvent[] = [
  {
    event_id: "agent-join-ops",
    occurred_at: "2026-11-09T14:05:00Z",
    kind: "space",
    actor: { kind: "agent", agent: { ...quill, sponsor: priya } },
    action: "Joined a space",
    target: { kind: "object", label: ops.name },
  },
  {
    event_id: "agent-knowledge",
    occurred_at: "2026-11-18T11:47:00Z",
    kind: "knowledge",
    actor: { kind: "agent", agent: { ...lark, sponsor: elena } },
    action: "Proposed a Knowledge change",
    target: { kind: "object", label: refundPolicy.title },
  },
];
export const auditVisibleSeed = [...events, ...recentAgentEvents];

const aleksandra = {
  id: world.worstCase.long.id,
  name: world.worstCase.long.name,
};
export const auditLongEvents: AuditEvent[] = [
  {
    event_id: "long-agent",
    occurred_at: "2026-11-30T09:58:00Z",
    kind: "knowledge",
    actor: {
      kind: "agent",
      agent: {
        ...lark,
        name: "Invoice-reconciliation-eu-west-production",
        sponsor: { ...aleksandra, former: true },
      },
    },
    action: "Proposed a Knowledge change",
    target: { kind: "object", label: world.worstCase.spaceName },
  },
  {
    event_id: "long-token",
    occurred_at: "2026-11-30T09:31:00Z",
    kind: "task",
    actor: {
      kind: "token",
      person: aleksandra,
      token: {
        id: "long",
        name: "weekly-report-for-partner-orders-outside-the-eu",
      },
    },
    action: "Created a task",
    target: {
      kind: "object",
      label: `${refundTask.key} ${refundTask.title}`,
      href: routePath("task", {
        namespace: world.org.slug,
        space: refundTask.space,
        key: refundTask.key,
      }),
    },
  },
  {
    event_id: "last-year",
    occurred_at: "2025-12-30T17:20:00Z",
    kind: "member",
    actor: {
      kind: "person",
      person: { id: "ana", name: world.worstCase.longNonLatinName },
    },
    action: "Removed a person",
    target: { kind: "person", person: priya },
  },
];

export function auditExportEvent(previousCount: number): AuditEvent {
  return {
    event_id: `export-${String(previousCount)}`,
    occurred_at: "2026-11-30T10:03:00Z",
    kind: "export",
    actor: { kind: "person", person: auditViewer },
    action: "Exported the audit log",
    target: { kind: "object", label: "CSV" },
  };
}
