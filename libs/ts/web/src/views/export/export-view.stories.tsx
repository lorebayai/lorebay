"use client";

import { formats } from "@lorebay/ui/format";
import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, userEvent, waitFor, within } from "storybook/test";

import type { ExportRecord } from "../../api/exports";
import { everySurface } from "../../sample/frame";
import {
  SettingsStorySection,
  useMountedSettingsStoryFrame,
} from "../../sample/settings";
import { englishTranslator } from "../../sample/translator";
import { exportDialog, exportRow, type ExportScope } from "./export-row";
import { ExportPanel } from "./export-view";

type StoryState = "ready-to-start" | "running" | "already-running" | "ready";

const now = Date.parse("2026-12-01T14:15:00Z");
const meId =
  world.people.find(({ name }) => name === world.me.name)?.id ??
  world.me.personal;

function sampleRecord(
  state: StoryState,
  scope: ExportScope,
): ExportRecord | null {
  const space = scope.kind === "space" ? scope.name : null;
  const name = scope.kind === "personal" ? world.me.name : scope.name;
  if (state === "running") {
    return {
      id: "00000000-0000-7000-8000-000000000001",
      scope: scope.kind === "space" ? "space" : "namespace",
      namespace: world.org.slug,
      space,
      name,
      state: "running",
      progress: { done: 12, total: 40 },
      started_by: meId,
      started_at: "2026-12-01T14:10:00Z",
      ready_at: null,
      expires_at: null,
      size: null,
    };
  }
  if (state === "ready") {
    return {
      id: "00000000-0000-7000-8000-000000000002",
      scope: scope.kind === "space" ? "space" : "namespace",
      namespace: world.org.slug,
      space,
      name,
      state: "ready",
      progress: { done: 40, total: 40 },
      started_by: meId,
      started_at: "2026-12-01T14:00:00Z",
      ready_at: "2026-12-01T14:10:00Z",
      expires_at: "2026-12-03T14:15:00Z",
      size: Math.round(14.2 * 1024 * 1024),
    };
  }
  return null;
}

function ExportStory({
  state,
  kind = "personal",
}: {
  state: StoryState;
  kind?: "personal" | "org";
}) {
  const [exportState, setExportState] = useState<StoryState>(state);
  const [dialogOpen, setDialogOpen] = useState(false);
  const { mountedFrame } = useMountedSettingsStoryFrame(everySurface, {
    singleKeyShortcuts: false,
    onNavigate: () => undefined,
  });
  const scope: ExportScope =
    kind === "org"
      ? { kind: "org", namespaceId: world.org.id, name: world.org.name }
      : { kind: "personal", namespaceId: meId };
  const starter =
    world.people.find(({ id }) => id === "elena")?.name ?? world.me.name;
  const conflict =
    exportState === "already-running"
      ? kind === "org"
        ? `An export of ${world.org.name} is already running, started by ${starter} at 10:42 AM.`
        : `An export is already running, started by ${starter} at 10:42 AM.`
      : undefined;
  const record = sampleRecord(exportState, scope);
  const title = englishTranslator("web.dataExport.page.title");
  const navItems =
    kind === "org"
      ? [
          {
            id: "org_export",
            label: title,
            href: `/${world.org.slug}/settings/export`,
          },
        ]
      : [];

  return (
    <SettingsStorySection
      {...mountedFrame}
      composition={kind === "org" ? "organization" : "shell"}
      screen={kind === "org" ? "host:org_export" : "profile"}
      settingsNavItems={navItems}
      title={title}
    >
      {(compact) => {
        const row = exportRow({
          t: englishTranslator,
          fmt: formats("en", "UTC"),
          scope,
          record,
          now,
          conflict,
          onStart: () => {
            setDialogOpen(true);
          },
          downloadHref:
            exportState === "ready" ? "#export-download" : undefined,
          compact,
        });
        const dialog = dialogOpen
          ? {
              ...exportDialog({
                t: englishTranslator,
                scope,
                ready: exportState === "ready",
              }),
              pending: false,
              onConfirm: () => {
                setExportState("running");
                setDialogOpen(false);
              },
              onClose: () => {
                setDialogOpen(false);
              },
            }
          : undefined;
        return <ExportPanel row={row} dialog={dialog} compact={compact} />;
      }}
    </SettingsStorySection>
  );
}

const meta = {
  title: "Account/Accounts/Export",
  component: ExportStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof ExportStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const ReadyToStart: Story = {
  name: "Export · ready to start",
  args: { state: "ready-to-start", kind: "personal" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: "Export…" }));
    const dialog = await page.findByRole("dialog", {
      name: "Export your spaces?",
    });
    await waitFor(async () => {
      await expect(dialog).toBeVisible();
      await expect(
        within(dialog).getByRole("button", { name: "Start the export" }),
      ).toBeVisible();
    });
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Cancel" }),
    );
  },
};

export const ReadyToStartPhone: Story = {
  name: "Export · ready to start on a phone",
  args: { state: "ready-to-start", kind: "personal" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Running: Story = {
  name: "Export · running",
  args: { state: "running", kind: "org" },
};

export const RunningPhone: Story = {
  name: "Export · running on a phone",
  args: { state: "running", kind: "org" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AlreadyRunning: Story = {
  name: "Export · already running",
  args: { state: "already-running", kind: "org" },
};

export const AlreadyRunningPhone: Story = {
  name: "Export · already running on a phone",
  args: { state: "already-running", kind: "org" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReadyToDownload: Story = {
  name: "Export · ready to download",
  args: { state: "ready", kind: "personal" },
};

export const ReadyToDownloadPhone: Story = {
  name: "Export · ready to download on a phone",
  args: { state: "ready", kind: "personal" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
