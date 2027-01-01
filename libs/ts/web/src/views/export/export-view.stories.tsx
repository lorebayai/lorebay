"use client";

import { formats } from "@lorebay/ui/format";
import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, userEvent, waitFor, within } from "storybook/test";

import {
  sampleExportNow,
  sampleExportRecord,
  sampleOrgExportStarter,
} from "../../sample/export-story";
import { personalSpaceNamespace } from "../../sample/personal-space";
import { everySurface } from "../../sample/frame";
import {
  SettingsStorySection,
  useMountedSettingsStoryFrame,
} from "../../sample/settings";
import { englishTranslator } from "../../sample/translator";
import { exportDialog, exportRow, type ExportScope } from "./export-row";
import { ExportPanel } from "./export-view";

type StoryState = "ready-to-start" | "running" | "already-running" | "ready";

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
      : { kind: "personal", namespaceId: personalSpaceNamespace.id };
  const conflict =
    exportState === "already-running"
      ? kind === "org"
        ? `An export of ${world.org.name} is already running, started by ${sampleOrgExportStarter} at 10:42 AM.`
        : `An export is already running, started by ${sampleOrgExportStarter} at 10:42 AM.`
      : undefined;
  const record = sampleExportRecord(exportState, scope);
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
      width="sheet"
    >
      {(compact) => {
        const row = exportRow({
          t: englishTranslator,
          fmt: formats("en", "UTC"),
          scope,
          record,
          now: sampleExportNow,
          conflict,
          onStart: () => {
            setDialogOpen(true);
          },
          downloadHref:
            exportState === "ready" ? "#export-download" : undefined,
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
    await userEvent.click(await page.findByRole("button", { name: "Start" }));
    const dialog = await page.findByRole("dialog", {
      name: "Export your spaces?",
    });
    await waitFor(async () => {
      await expect(dialog).toBeVisible();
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
