import { expect, userEvent, within } from "storybook/test";
import { useState } from "react";
import { world } from "@lorebay/ui/story-data";
import { requiredFixture } from "../../../../sample/required-fixture";
import {
  fileCatalog,
  restoreCatalogCopy,
} from "../../../../sample/space-file-catalog";
import { routePath } from "../../../../routes";
import {
  SpaceStoryDestination,
  useSpaceStoryNavigation,
} from "../../../../sample/space-story-route";
import { useSpaceStorySession } from "../../../../sample/story-session";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { TaskStory } from "../../../../sample/task-story";

const meta = {
  title: "Spaces/Files/Task files",
  component: TaskStory,
  parameters: { layout: "fullscreen" },
  args: { state: "review" },
} satisfies Meta<typeof TaskStory>;
export default meta;
type Story = StoryObj<typeof meta>;
const historicalHref =
  routePath("task", { namespace: world.org.slug, space: "crew", key: "T-73" }) +
  "?v=3";

function HistoricalResult({ phone = false, restored = false }) {
  const session = useSpaceStorySession([]);
  const [destination, navigate] = useSpaceStoryNavigation(historicalHref);
  const [seed] = useState(() => {
    if (!restored) return;
    const catalog = fileCatalog("default", world.me.name);
    const item = requiredFixture(
      catalog.versions["launch-deck"],
      "Launch deck",
    );
    const copy = requiredFixture(
      item.versions.find(({ number }) => number === 2),
      "Launch deck v2",
    );
    return {
      ...catalog,
      versions: {
        ...catalog.versions,
        "launch-deck": restoreCatalogCopy(item, copy, world.me.name, "Nov 25"),
      },
    };
  });
  return (
    <SpaceStoryDestination
      href={destination ?? historicalHref}
      phone={phone}
      session={
        session.catalog || !seed ? session : { ...session, catalog: seed }
      }
      onBack={() => {
        navigate();
      }}
      navigate={navigate}
    />
  );
}

export const FilesReview: Story = {
  name: "A task's files",
  args: { state: "files-review" },
};

export const FilesReviewPhone: Story = {
  name: "A task's files on a phone",
  args: { state: "files-review", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FilesFirst: Story = {
  name: "Files · First version",
  args: { state: "files-first" },
};

export const FilesFirstPhone: Story = {
  name: "Files · First version on a phone",
  args: { state: "files-first", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FilesReturned: Story = {
  name: "Files · Returned",
  args: { state: "files-returned" },
};

export const FilesReturnedPhone: Story = {
  name: "Files · Returned on a phone",
  args: { state: "files-returned", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FilesAccepted: Story = {
  name: "Files · Accepted",
  args: { state: "files-accepted" },
};

export const FilesAcceptedPhone: Story = {
  name: "Files · Accepted on a phone",
  args: { state: "files-accepted", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FilesMany: Story = {
  name: "Files · Many files",
  args: { state: "files-many" },
};

export const FilesManyPhone: Story = {
  name: "Files · Many files on a phone",
  args: { state: "files-many", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FilesMixed: Story = {
  name: "Files · Mixed file kinds",
  args: { state: "files-mixed" },
};

export const FilesMixedPhone: Story = {
  name: "Files · Mixed file kinds on a phone",
  args: { state: "files-mixed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FilesNone: Story = {
  name: "Files · No files",
  args: { state: "files-none" },
};

export const FilesNonePhone: Story = {
  name: "Files · No files on a phone",
  args: { state: "files-none", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FilesPanel: Story = {
  name: "Files · In the Tasks panel",
  args: { state: "files-panel" },
};

export const FilesPanelPhone: Story = {
  name: "Files · In the Tasks panel on a phone",
  args: { state: "files-panel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const HistoricalResultNewerCopy: Story = {
  name: "Newer copy",
  render: ({ phone }) => <HistoricalResult phone={phone} />,
};

export const HistoricalResultNewerCopyPhone: Story = {
  ...HistoricalResultNewerCopy,
  name: "Newer copy on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const HistoricalResultRestoredCopy: Story = {
  ...HistoricalResultNewerCopy,
  name: "Restored copy",
  render: ({ phone }) => <HistoricalResult phone={phone} restored />,
};

export const HistoricalResultRestoredCopyPhone: Story = {
  ...HistoricalResultRestoredCopy,
  name: "Restored copy on a phone",
  args: { phone: true },
  globals: HistoricalResultNewerCopyPhone.globals,
};

export const TaskDrafts: Story = {
  name: "A task's drafts",
  args: { state: "working" },
};

function openTaskFiles(
  label: string,
  key: string,
  space: string,
): NonNullable<Story["play"]> {
  return async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const link = await page.findByRole("link", { name: label });
    const address = routePath("files", {
      namespace: world.org.slug,
      space,
    });
    await expect(link).toHaveAttribute("href", address + `?task=${key}`);
    await userEvent.click(link);
    await expect(
      await page.findByRole("heading", { name: "Files" }),
    ).toBeVisible();
    await expect(
      await page.findByText("0 files", { exact: true }),
    ).toBeVisible();
    await expect(
      page.queryByRole("button", { name: /Crew FAQ|Invoice batch/u }),
    ).not.toBeInTheDocument();
  };
}

export const InterviewDraftFiles: Story = {
  name: "Interview task files stay scoped to the task",
  args: { state: "working" },
  play: openTaskFiles("Interview follow-ups", "T-47", "research"),
};

export const OrderDraftFiles: Story = {
  name: "Order task files stay scoped to the task",
  args: { state: "working-steps" },
  play: openTaskFiles("Matched orders", "T-41", "ops"),
};

export const SupportDraftFiles: Story = {
  name: "Support task files stay scoped to the task",
  args: { state: "working-quiet" },
  play: openTaskFiles("Support replies", "T-46", "ops"),
};
