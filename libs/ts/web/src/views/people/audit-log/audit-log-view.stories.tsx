import { person, world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect } from "storybook/test";
import { sharedFrame } from "../../../sample/frame";
import { requiredFixture } from "../../../sample/required-fixture";
import { settingsStoryFrame } from "../../../sample/settings";
import { storyFrameNamespaceSettings } from "../../../sample/story-frame";
import { useSpaceStorySession } from "../../../sample/story-session";
import { SettingsFrame } from "../../../shell/settings-frame";
import { AuditLogView } from "./audit-log-view";
import {
  auditActor,
  auditTarget,
  auditChoices,
  newestAuditEvents,
  type AuditEvent,
  type AuditFilters,
} from "./model";

const jordan = requiredFixture(person("jordan"), "Jordan Ellis");
const priya = {
  ...requiredFixture(person("priya"), "Priya Nair"),
  former: true,
};
const dana = requiredFixture(person("dana"), "Dana Brooks");
const quill = requiredFixture(
  world.agents.find(({ id }) => id === "quill"),
  "Quill",
);
const namespace = {
  id: world.org.slug,
  slug: world.org.slug,
  name: world.org.name,
};
const events = [
  {
    event_id: "role",
    occurred_at: "2026-11-30T10:02:00Z",
    kind: "role",
    actor: { kind: "person", person: jordan },
    action: "Changed a role",
    target: { kind: "person", person: dana },
  },
  {
    event_id: "join",
    occurred_at: "2026-11-06T09:40:00Z",
    kind: "space",
    actor: { kind: "agent", agent: { ...quill, sponsor: priya } },
    action: "Joined a space",
    target: { kind: "object", label: "Crew launch" },
  },
  {
    event_id: "task",
    occurred_at: "2026-11-29T17:11:00Z",
    kind: "task",
    actor: {
      kind: "token",
      person: dana,
      token: { id: "weekly-report", name: "weekly-report" },
    },
    action: "Created a task",
    target: { kind: "object", label: "T-41 Refunds batch 3" },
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
    actor: { kind: "person", person: jordan },
    action: "Removed a person",
    target: { kind: "person", person: priya },
  },
  {
    event_id: "older-access",
    occurred_at: "2026-10-25T10:02:00Z",
    kind: "space",
    actor: { kind: "person", person: jordan },
    action: "Changed access in an older month",
    target: { kind: "object", label: "Ops & support" },
  },
] satisfies AuditEvent[];
const lark = requiredFixture(
  world.agents.find(({ id }) => id === "lark"),
  "Lark",
);
const elena = requiredFixture(person("elena"), "Elena Ortiz");
const lastThirtyDays = {
  from: "2026-11-01",
  to: "2026-11-30",
  preset: "last-30-days",
} satisfies NonNullable<AuditFilters["range"]>;
const privateEvents: readonly Pick<
  AuditEvent,
  "actor" | "occurred_at" | "kind"
>[] = [
  {
    actor: { kind: "agent", agent: { ...quill, sponsor: priya } },
    occurred_at: "2026-11-10T10:00:00Z",
    kind: "space",
  },
  {
    actor: { kind: "person", person: jordan },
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
    target: { kind: "object", label: "Ops & support" },
  },
  {
    event_id: "agent-knowledge",
    occurred_at: "2026-11-18T11:47:00Z",
    kind: "knowledge",
    actor: { kind: "agent", agent: { ...lark, sponsor: elena } },
    action: "Proposed a Knowledge change",
    target: { kind: "object", label: "Refund policy" },
  },
];
const visibleSeed = [...events, ...recentAgentEvents];

function csvRow(fields: readonly string[]) {
  return fields.map((field) => `"${field.replaceAll('"', '""')}"`).join(",");
}

function downloadAuditCsv(records: readonly AuditEvent[]) {
  const csv = [
    csvRow(["Time", "Actor", "Action", "Target"]),
    ...records.map((record) => {
      const actor = auditActor(record.actor);
      return csvRow([
        record.occurred_at,
        actor.name + (actor.actorNote ?? ""),
        record.action,
        record.target ? auditTarget(record.target) : "",
      ]);
    }),
  ].join("\r\n");
  const href = URL.createObjectURL(
    new Blob([csv], { type: "text/csv;charset=utf-8" }),
  );
  const link = document.createElement("a");
  link.href = href;
  link.download = "audit-log.csv";
  document.body.append(link);
  link.click();
  link.remove();
  window.setTimeout(() => {
    URL.revokeObjectURL(href);
  }, 1000);
}

function matches(
  event: Pick<AuditEvent, "actor" | "occurred_at" | "kind">,
  filters: AuditFilters,
) {
  const actor = event.actor;
  const personId =
    actor.kind === "agent"
      ? actor.agent.sponsor.id
      : actor.kind === "person" || actor.kind === "token"
        ? actor.person.id
        : undefined;
  const date = event.occurred_at.slice(0, 10);
  return (
    (!filters.person || filters.person === personId) &&
    (!filters.kind || filters.kind === event.kind) &&
    (!filters.actor ||
      (filters.actor === "agents"
        ? actor.kind === "agent"
        : actor.kind === "person" || actor.kind === "token")) &&
    (!filters.range ||
      ((!filters.range.from || date >= filters.range.from) &&
        date <= filters.range.to))
  );
}

function AuditStory({
  phone = false,
  initial = "all",
}: {
  phone?: boolean;
  initial?: "all" | "agents" | "export";
}) {
  const session = useSpaceStorySession();
  const [filters, setFilters] = useState<AuditFilters>(
    initial === "agents"
      ? { actor: "agents", range: lastThirtyDays }
      : initial === "export"
        ? { range: lastThirtyDays }
        : {},
  );
  const [page, setPage] = useState(1);
  const [settings, showSettings] = useState(false);
  const [shortcuts, setShortcuts] = useState(false);
  const [records, setRecords] = useState(visibleSeed);
  const choices = auditChoices(records);
  const hidden = privateEvents.filter((event) =>
    matches(event, filters),
  ).length;
  const visible = newestAuditEvents(
    records.filter((event) => matches(event, filters)),
  );
  const size = 4;
  const frame = settingsStoryFrame(undefined, {
    singleKeyShortcuts: shortcuts,
    onSingleKeyShortcutsChange: setShortcuts,
    onNavigate: () => {
      showSettings(true);
    },
  });
  return (
    <SettingsFrame
      {...frame}
      settingsNamespace={storyFrameNamespaceSettings(
        { ...sharedFrame, viewer: jordan },
        { session },
      )}
      composition="organization"
      viewer={jordan}
      screen="audit-log"
      title={settings ? "Rowanfield settings" : "Audit log"}
      initialIndex={settings ? "namespace" : undefined}
      key={String(settings)}
    >
      {!settings && (
        <AuditLogView
          namespace={namespace}
          phone={phone}
          events={visible.slice((page - 1) * size, page * size)}
          hidden={hidden ? { events: hidden, private_spaces: 1 } : undefined}
          filters={filters}
          onFiltersChange={(next) => {
            setFilters(next);
            setPage(1);
          }}
          who={choices.who}
          what={choices.what}
          today="2026-11-30"
          page={{
            number: page,
            count: Math.max(1, Math.ceil(visible.length / size)),
          }}
          onPageChange={setPage}
          onExport={(selected) => {
            const csvRecords = newestAuditEvents(
              records.filter((event) => matches(event, selected)),
            );
            downloadAuditCsv(csvRecords);
            setRecords((prior) => [
              {
                event_id: `export-${String(prior.length)}`,
                occurred_at: "2026-11-30T10:03:00Z",
                kind: "export",
                actor: { kind: "person", person: jordan },
                action: "Exported the audit log",
                target: { kind: "object", label: "CSV" },
              },
              ...prior,
            ]);
            setPage(1);
          }}
          canReadSettings
          onBack={() => {
            showSettings(true);
          }}
        />
      )}
    </SettingsFrame>
  );
}

const meta = {
  title: "People/People/Audit log",
  component: AuditStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof AuditStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const AuditLog: Story = {
  name: "Audit log",
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Next audit log page" }),
    );
    await expect(await canvas.findByText(/Removed a person/)).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "Previous audit log page" }),
    );
  },
};

export const Narrowed: Story = {
  name: "The audit log narrowed",
  args: { initial: "agents" },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("1 event in 1 private space")).toBeVisible();
    await expect(
      canvas.getByText(/Proposed a Knowledge change/u),
    ).toBeVisible();
    await expect(canvas.queryByText(/Changed a role/u)).toBeNull();
  },
};

export const ExportCsv: Story = {
  name: "Export CSV",
  args: { initial: "export" },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const document = canvasElement.ownerDocument;
    let downloaded: Promise<string> | undefined;
    function observeDownload(event: MouseEvent) {
      const link = event.target;
      if (
        link instanceof HTMLAnchorElement &&
        link.download === "audit-log.csv"
      ) {
        downloaded = fetch(link.href).then((response) => response.text());
      }
    }
    document.addEventListener("click", observeDownload);
    try {
      await userEvent.click(canvas.getByRole("button", { name: "Export CSV" }));
      const csv = await downloaded;
      await expect(csv).toContain('"Quill for Priya Nair, former member"');
      await expect(csv).toContain('"Dana Brooks via token weekly-report"');
      await expect(csv).not.toContain("Changed access in an older month");
      await expect(csv?.split("\r\n")).toHaveLength(8);
    } finally {
      document.removeEventListener("click", observeDownload);
    }
    const list = await canvas.findByRole("list", { name: "Audit events" });
    await expect(list.firstElementChild).toHaveTextContent(
      "Exported the audit log",
    );
    await expect(list.firstElementChild).toHaveTextContent("Jordan Ellis");
  },
};

export const AuditLogPhone: Story = {
  name: "Audit log on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
