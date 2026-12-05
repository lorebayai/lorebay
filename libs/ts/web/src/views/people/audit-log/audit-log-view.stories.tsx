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
const dana = requiredFixture(person("dana"), "Dana Kim");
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
    occurred_at: "2026-11-30T09:40:00Z",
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
] satisfies AuditEvent[];
const choices = auditChoices(events);

function csvRow(fields: readonly string[]) {
  return fields.map((field) => `"${field.replaceAll('"', '""')}"`).join(",");
}

function downloadAuditCsv(records: readonly AuditEvent[]) {
  const csv = [
    csvRow(["Time", "Actor", "Action", "Target"]),
    ...records.map((record) =>
      csvRow([
        record.occurred_at,
        auditActor(record.actor).name,
        record.action,
        record.target ? auditTarget(record.target) : "",
      ]),
    ),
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

function matches(event: AuditEvent, filters: AuditFilters) {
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
  narrow = false,
}: {
  phone?: boolean;
  narrow?: boolean;
}) {
  const session = useSpaceStorySession();
  const [filters, setFilters] = useState<AuditFilters>(
    narrow ? { person: jordan.id, kind: "role", actor: "people" } : {},
  );
  const [page, setPage] = useState(1);
  const [settings, showSettings] = useState(false);
  const [shortcuts, setShortcuts] = useState(false);
  const [exported, setExported] = useState<number>();
  const visible = newestAuditEvents(
    events.filter((event) => matches(event, filters)),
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
      {exported !== undefined && (
        <p role="status">
          {exported === 1 ? "1 event" : `${String(exported)} events`} exported.
        </p>
      )}
      {!settings && (
        <AuditLogView
          namespace={namespace}
          phone={phone}
          events={visible.slice((page - 1) * size, page * size)}
          hidden={
            Object.values(filters).some(Boolean)
              ? undefined
              : { events: 4, private_spaces: 1 }
          }
          filters={filters}
          onFiltersChange={(next) => {
            setFilters(next);
            setPage(1);
            setExported(undefined);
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
              events.filter((event) => matches(event, selected)),
            );
            downloadAuditCsv(csvRecords);
            setExported(csvRecords.length);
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
  args: { narrow: true },
};

export const ExportCsv: Story = {
  name: "Export CSV",
  args: { narrow: true },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Export CSV" }));
    await expect(await canvas.findByText("1 event exported.")).toBeVisible();
  },
};

export const AuditLogPhone: Story = {
  name: "Audit log on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
