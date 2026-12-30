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
    kind: "person.changed",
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
    occurred_at: "2026-11-30T09:40:00Z",
    kind: "member.joined",
    actor: { kind: "agent", agent: { ...quill, sponsor: priya } },
    action: "Joined a space",
    target: {
      kind: "agent",
      agent: { id: quill.id, name: quill.name, harness: quill.harness },
    },
    space: { id: crew.id, slug: crew.id, name: crew.name },
  },
  {
    event_id: "task",
    occurred_at: "2026-11-29T17:11:00Z",
    kind: "task.planned",
    actor: {
      kind: "token",
      person: dana,
      token: { id: weeklyReport.id, name: weeklyReport.name },
    },
    action: "Planned a task",
    target: {
      kind: "object",
      id: refundTask.key,
      key: refundTask.key,
      name: refundTask.title,
      label: refundTask.title,
      href: routePath("task", {
        namespace: world.org.slug,
        space: refundTask.space,
        key: refundTask.key,
      }),
    },
    space: { id: crew.id, slug: crew.id, name: crew.name },
  },
  {
    event_id: "retention",
    occurred_at: "2026-11-12T16:10:00Z",
    kind: "agent.disconnected",
    actor: { kind: "lorebay" },
    action: "Disconnected an agent",
    target: {
      kind: "agent",
      agent: { id: quill.id, name: quill.name, harness: quill.harness },
    },
  },
  {
    event_id: "removed",
    occurred_at: "2026-11-12T16:00:00Z",
    kind: "person.removed",
    actor: { kind: "person", person: auditViewer },
    action: "Removed a person",
    target: { kind: "person", person: priya },
  },
  {
    event_id: "older-access",
    occurred_at: "2026-10-25T10:02:00Z",
    kind: "space.changed",
    actor: { kind: "person", person: auditViewer },
    action: "Changed a space",
    target: { kind: "object", id: ops.id, name: ops.name, label: ops.name },
    space: { id: ops.id, slug: ops.id, name: ops.name },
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
    kind: "space.changed",
  },
  {
    actor: { kind: "person", person: auditViewer },
    occurred_at: "2026-11-20T10:00:00Z",
    kind: "person.changed",
  },
  {
    actor: { kind: "person", person: dana },
    occurred_at: "2026-11-12T10:00:00Z",
    kind: "space.changed",
  },
  {
    actor: { kind: "person", person: priya },
    occurred_at: "2026-10-25T10:00:00Z",
    kind: "task.planned",
  },
];
const recentAgentEvents: AuditEvent[] = [
  {
    event_id: "agent-join-ops",
    occurred_at: "2026-11-09T14:05:00Z",
    kind: "member.joined",
    actor: { kind: "agent", agent: { ...quill, sponsor: priya } },
    action: "Joined a space",
    target: {
      kind: "agent",
      agent: { id: quill.id, name: quill.name, harness: quill.harness },
    },
    space: { id: ops.id, slug: ops.id, name: ops.name },
  },
  {
    event_id: "agent-knowledge",
    occurred_at: "2026-11-18T11:47:00Z",
    kind: "knowledge.proposed",
    actor: { kind: "agent", agent: { ...lark, sponsor: elena } },
    action: "Proposed a Knowledge change",
    target: {
      kind: "object",
      id: refundPolicy.id,
      name: refundPolicy.title,
      label: refundPolicy.title,
    },
    space: { id: ops.id, slug: ops.id, name: ops.name },
  },
];
export const auditVisibleSeed = [...events, ...recentAgentEvents];

const aleksandra = {
  id: world.worstCase.long.id,
  name: world.worstCase.long.name,
  former: true,
};
export const auditLongEvents: AuditEvent[] = [
  {
    event_id: "long-agent",
    occurred_at: "2026-11-30T09:58:00Z",
    kind: "knowledge.proposed",
    actor: {
      kind: "agent",
      agent: {
        ...lark,
        name: "Invoice-reconciliation-eu-west-production",
        sponsor: aleksandra,
      },
    },
    action: "Proposed a Knowledge change",
    target: {
      kind: "object",
      id: "long-space",
      name: world.worstCase.spaceName,
      label: world.worstCase.spaceName,
    },
    space: {
      id: "long-space",
      slug: "long-space",
      name: world.worstCase.spaceName,
    },
  },
  {
    event_id: "long-token",
    occurred_at: "2026-11-30T09:31:00Z",
    kind: "task.planned",
    actor: {
      kind: "token",
      person: aleksandra,
      token: {
        id: "long",
        name: "weekly-report-for-partner-orders-outside-the-eu",
      },
    },
    action: "Planned a task",
    target: {
      kind: "object",
      id: refundTask.key,
      key: refundTask.key,
      name: refundTask.title,
      label: refundTask.title,
      href: routePath("task", {
        namespace: world.org.slug,
        space: refundTask.space,
        key: refundTask.key,
      }),
    },
    space: { id: crew.id, slug: crew.id, name: crew.name },
  },
  {
    event_id: "last-year",
    occurred_at: "2025-12-30T17:20:00Z",
    kind: "person.removed",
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
    kind: "audit_log.exported",
    actor: { kind: "person", person: auditViewer },
    action: "Exported the audit log",
  };
}
