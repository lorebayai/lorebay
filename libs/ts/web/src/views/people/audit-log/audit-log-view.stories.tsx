import { englishTranslator } from "../../../sample/translator";
import { formats } from "@lorebay/ui/format";
import type { LoadMoreState } from "@lorebay/ui/load-more";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import {
  auditExportEvent,
  auditLastThirtyDays as lastThirtyDays,
  auditLongEvents as longEvents,
  auditNamespace as namespace,
  auditPrivateEvents as privateEvents,
  auditViewer as jordan,
  auditVisibleSeed as visibleSeed,
} from "../../../sample/audit-log";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { expect, waitFor, within } from "storybook/test";
import { sharedFrame } from "../../../sample/frame";
import { settingsStoryFrame } from "../../../sample/settings";
import { storyFrameNamespaceSettings } from "../../../sample/story-frame";
import { useSpaceStorySession } from "../../../sample/story-session";
import { SettingsFrame } from "../../../shell/settings-frame";
import { AuditLogView, type AuditLogViewProps } from "./audit-log-view";
import {
  auditActorText,
  auditChoices,
  auditTarget,
  newestAuditEvents,
  type AuditEvent,
  type AuditFilters,
} from "./model";

function csvRow(fields: readonly string[]) {
  return fields
    .map(
      (field) =>
        `"${field.replace(/[\u2068\u2069]/gu, "").replaceAll('"', '""')}"`,
    )
    .join(",");
}

function downloadAuditCsv(records: readonly AuditEvent[]) {
  const csv = [
    csvRow(["Time", "Actor", "Action", "Target"]),
    ...records.map((record) =>
      csvRow([
        record.occurred_at,
        auditActorText(englishTranslator, record.actor),
        record.action,
        record.target ? auditTarget(englishTranslator, record.target) : "",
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
  records: seed = visibleSeed,
  initialFilters,
  initialSize = 5,
  withPrivate = true,
  availability,
  exportOutcome,
  initialFiltersOpen,
  initialEntryId,
  initialLoadMoreState,
}: {
  phone?: boolean;
  initial?: "all" | "agents" | "export";
  records?: readonly AuditEvent[];
  initialFilters?: AuditFilters;
  initialSize?: number;
  withPrivate?: boolean;
  availability?: AuditLogViewProps["availability"];
  exportOutcome?: WriteOutcome;
  initialFiltersOpen?: boolean;
  initialEntryId?: string;
  initialLoadMoreState?: LoadMoreState;
}) {
  const session = useSpaceStorySession();
  const [filters, setFilters] = useState<AuditFilters>(
    initialFilters ??
      (initial === "agents"
        ? { actor: "agents", range: lastThirtyDays }
        : initial === "export"
          ? { range: lastThirtyDays }
          : {}),
  );
  const [shownCount, setShownCount] = useState(initialSize);
  const [loadedMore, setLoadedMore] = useState(false);
  const [settings, showSettings] = useState(false);
  const [shortcuts, setShortcuts] = useState(false);
  const [records, setRecords] = useState(seed);
  const choices = auditChoices(
    englishTranslator,
    records,
    formats("en").compare,
  );
  const hidden = withPrivate
    ? privateEvents.filter((event) => matches(event, filters)).length
    : 0;
  const visible = newestAuditEvents(
    records.filter((event) => matches(event, filters)),
  );
  const pageEvents = visible.slice(0, shownCount);
  const hasMore = visible.length > shownCount;
  const loadMoreState: LoadMoreState | undefined =
    initialLoadMoreState ?? (hasMore ? "more" : loadedMore ? "end" : undefined);

  function handleExport(selected: AuditFilters) {
    const csvRecords = newestAuditEvents(
      records.filter((event) => matches(event, selected)),
    );
    downloadAuditCsv(csvRecords);
    setRecords((prior) => [auditExportEvent(prior.length), ...prior]);
    return Promise.resolve(undefined);
  }

  const frame = settingsStoryFrame(undefined, {
    singleKeyShortcuts: shortcuts,
    onSingleKeyShortcutsChange: setShortcuts,
    onNavigate: () => {
      showSettings(true);
    },
  });

  function renderFrame(
    body: ReactNode,
    headerAction: ReactNode,
    options?: { hideHeading?: boolean },
  ) {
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
        width="list"
        title={settings ? "Rowanfield settings" : "Audit log"}
        headerAction={settings ? undefined : headerAction}
        hideHeading={options?.hideHeading}
        initialIndex={settings ? "namespace" : undefined}
        key={String(settings)}
      >
        {!settings && body}
      </SettingsFrame>
    );
  }

  if (settings) return renderFrame(null, null);

  return (
    <AuditLogView
      namespace={namespace}
      released={frame.released}
      permissions={new Set(["read_tenant", "read_content"])}
      spaces={frame.spaces}
      phone={phone}
      events={pageEvents}
      hidden={hidden ? { events: hidden, private_spaces: 1 } : undefined}
      filters={filters}
      onFiltersChange={(next) => {
        setFilters(next);
        setShownCount(initialSize);
        setLoadedMore(false);
      }}
      who={choices.who}
      what={choices.what}
      today="2026-11-30"
      hasMore={hasMore}
      loadMoreState={loadMoreState}
      onLoadMore={() => {
        setLoadedMore(true);
        setShownCount((prior) => prior + 4);
      }}
      onExport={handleExport}
      initialExportOutcome={exportOutcome}
      availability={availability}
      initialFiltersOpen={initialFiltersOpen}
      initialEntryId={initialEntryId}
      renderFrame={renderFrame}
    />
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
    const loadMore = canvas.getByRole("button", { name: "Load more events" });
    await userEvent.click(loadMore);
    await expect(await canvas.findByText(/disconnected/i)).toBeVisible();
  },
};

export const Narrowed: Story = {
  name: "The audit log narrowed",
  args: { initial: "agents" },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("1 event in 1 private space")).toBeVisible();
    await expect(canvas.getByText(/proposed a change to/u)).toBeVisible();
    await expect(canvas.queryByText(/changed .*role/u)).toBeNull();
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
      await userEvent.click(canvas.getByRole("button", { name: "Export" }));
      const csv = await downloaded;
      await expect(csv).toContain('"Quill · Sponsor is a former member"');
      await expect(csv).toContain('"Dana Brooks via token weekly-report"');
      await expect(csv).not.toContain("Changed a space");
      await expect(csv?.split("\r\n")).toHaveLength(8);
    } finally {
      document.removeEventListener("click", observeDownload);
    }
    const list = await canvas.findByRole("list", { name: "Audit events" });
    await expect(list).toHaveTextContent("exported the audit log");
    await expect(list).toHaveTextContent("Jordan Ellis");
  },
};

export const LongNames: Story = {
  name: "Long names and targets",
  args: { records: longEvents, withPrivate: false },
};

export const LoadMoreFailed: Story = {
  name: "Load more events",
  args: { initialSize: 4, initialLoadMoreState: "failed" },
};

const expectExportUnavailable: NonNullable<Story["play"]> = async ({
  canvasElement,
}) => {
  const page = within(canvasElement.ownerDocument.body);
  await expect(
    page.queryByRole("button", { name: "Export" }),
  ).not.toBeInTheDocument();
};

export const Loading: Story = {
  name: "The audit log loading",
  args: { availability: "loading" },
  play: expectExportUnavailable,
};

export const LoadFailed: Story = {
  name: "The audit log can’t load",
  args: { availability: "failed" },
  play: expectExportUnavailable,
};

export const Offline: Story = {
  name: "The audit log offline",
  args: { availability: "stale" },
};

export const Empty: Story = {
  name: "No events yet",
  args: { records: [], withPrivate: false },
};

export const NoMatch: Story = {
  name: "No events for these filters",
  args: {
    initialFilters: { person: "dana", actor: "agents" },
    withPrivate: false,
  },
};

export const PrivateOnly: Story = {
  name: "Only private events for these filters",
  args: { initialFilters: { person: "dana", kind: "space.changed" } },
};

export const ExportPending: Story = {
  name: "An export on its way",
  args: { exportOutcome: { kind: "pending" } },
};

export const ExportFailed: Story = {
  name: "An export that failed",
  args: {
    exportOutcome: {
      kind: "failed",
      message: "Couldn’t export the audit log.",
    },
  },
};

export const ExportRefused: Story = {
  name: "An export refused",
  args: {
    exportOutcome: {
      kind: "refused",
      message: "Only Admins of Rowanfield export its audit log.",
    },
  },
};

export const AuditLogPhone: Story = {
  name: "Audit log on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OneEntryPhone: Story = {
  name: "One entry on a phone",
  args: { phone: true, initialEntryId: "task" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BackPhone: Story = {
  name: "Back to settings from the audit log on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const back = canvasElement.querySelector<HTMLElement>(
      "button[data-settings-back]",
    );
    if (!back) throw new Error("Missing settings Back button.");
    await userEvent.click(back);
    await waitFor(async () => {
      const nav = canvasElement.querySelector<HTMLElement>(
        "nav[data-settings-org-index]",
      );
      await expect(nav).toBeVisible();
    });
    await expect(canvas.queryByRole("button", { name: "Export" })).toBeNull();
  },
};

export const NarrowedPhone: Story = {
  name: "The audit log narrowed on a phone",
  args: { phone: true, initial: "agents" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FiltersPhone: Story = {
  name: "Audit log filters on a phone",
  args: { phone: true, initialFiltersOpen: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EmptyPhone: Story = {
  name: "No events yet on a phone",
  args: { phone: true, records: [], withPrivate: false },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LoadFailedPhone: Story = {
  name: "The audit log can’t load on a phone",
  args: { phone: true, availability: "failed" },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: expectExportUnavailable,
};

export const LongNamesPhone: Story = {
  name: "Long names and targets on a phone",
  args: { phone: true, records: longEvents, withPrivate: false },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ExportCsvPhone: Story = {
  name: "Export CSV on a phone",
  args: {
    phone: true,
    exportOutcome: {
      kind: "failed",
      message: "Couldn’t export the audit log.",
    },
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
