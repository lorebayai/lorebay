import { everySurface } from "../../../../sample/frame";
import {
  intersectSampleRouteScope,
  SampleRouteScope,
} from "../../../../sample/sample-destination";
import { expect, userEvent, within } from "storybook/test";
import { useContext, useState, type ReactNode } from "react";
import { world } from "@lorebay/ui/story-data";
import { requiredFixture } from "../../../../sample/required-fixture";
import {
  fileCatalog,
  restoreCatalogCopy,
} from "../../../../sample/space-file-catalog";
import { routePath } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
import { basedRouteHref } from "../../../../shell/route-navigation";
import {
  SpaceStoryDestination,
  useSpaceStoryNavigation,
} from "../../../../sample/space-story-route";
import { useSpaceStorySession } from "../../../../sample/story-session";
import type { Meta, StoryObj } from "@storybook/react-vite";
import type { TaskFileAdding } from "./add-file";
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

export const PersonAddedFile: Story = {
  name: "A file added by a person",
  args: { state: "files-person-added" },
  tags: ["rtl"],
};

export const PersonAddedFilePhone: Story = {
  name: "A file added by a person on a phone",
  args: { state: "files-person-added", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const noop = () => {};
const addOnly: TaskFileAdding = {
  onChoose: noop,
  onDrop: noop,
  onDismiss: noop,
  rows: [],
};

const sendingAdding: TaskFileAdding = {
  ...addOnly,
  onRetry: noop,
  rows: [
    {
      key: "row-1",
      name: "launch-venue-floorplan.jpg",
      size: 2_400_000,
      phase: "sending",
      received: 0,
    },
    {
      key: "row-2",
      name: "signed-catering-quote-final-revision-from-vendor.pdf",
      size: 14_680_064,
      phase: "sending",
      received: 10_485_760,
    },
  ],
};

const secretRefusalAdding: TaskFileAdding = {
  ...addOnly,
  rows: [
    {
      key: "row-secret",
      name: "staging-config-notes.txt",
      size: 4_820,
      phase: "refused",
      received: 0,
      code: "file.secret_found",
      detail:
        "staging-config-notes.txt holds a secret on line 14; remove it and store again.",
    },
  ],
};

const failedAdding: TaskFileAdding = {
  ...addOnly,
  onRetry: noop,
  rows: [
    {
      key: "row-failed",
      name: "signed-catering-quote.pdf",
      size: 14_680_064,
      phase: "failed",
      received: 5_242_880,
      code: "network",
    },
  ],
};

export const AddFileButtonState: Story = {
  name: "Add a file",
  args: { state: "files-review", adding: addOnly },
};

export const AddFileButtonStatePhone: Story = {
  name: "Add a file on a phone",
  args: { state: "files-review", phone: true, adding: addOnly },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddFileEmpty: Story = {
  name: "Add a file · Empty",
  args: { state: "files-none", adding: addOnly },
};

export const AddFileEmptyPhone: Story = {
  name: "Add a file · Empty on a phone",
  args: { state: "files-none", phone: true, adding: addOnly },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddFileSending: Story = {
  name: "Add a file · Sending",
  args: { state: "files-review", adding: sendingAdding },
};

export const AddFileSendingPhone: Story = {
  name: "Add a file · Sending on a phone",
  args: { state: "files-review", phone: true, adding: sendingAdding },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddFileSecretRefusal: Story = {
  name: "Add a file · Secret refusal",
  args: { state: "files-review", adding: secretRefusalAdding },
};

export const AddFileSecretRefusalPhone: Story = {
  name: "Add a file · Secret refusal on a phone",
  args: { state: "files-review", phone: true, adding: secretRefusalAdding },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddFileFailed: Story = {
  name: "Add a file · Connection failure",
  args: { state: "files-review", adding: failedAdding },
};

export const AddFileFailedPhone: Story = {
  name: "Add a file · Connection failure on a phone",
  args: { state: "files-review", phone: true, adding: failedAdding },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddFileDoneTask: Story = {
  name: "Add a file · Done task",
  args: { state: "files-person-added", adding: addOnly },
};

export const AddFileDoneTaskPhone: Story = {
  name: "Add a file · Done task on a phone",
  args: { state: "files-person-added", phone: true, adding: addOnly },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddFileWorkingTask: Story = {
  name: "Add a file · Working task",
  args: { state: "working", adding: addOnly },
};

export const AddFileWorkingTaskPhone: Story = {
  name: "Add a file · Working task on a phone",
  args: { state: "working", phone: true, adding: addOnly },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddFileViewer: Story = {
  name: "Add a file · Viewer",
  args: { state: "files-review" },
};

export const AddFileViewerPhone: Story = {
  name: "Add a file · Viewer on a phone",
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
  base = "",
): NonNullable<Story["play"]> {
  return async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const link = await page.findByRole("link", {
      name: new RegExp(label, "u"),
    });
    const address = requiredFixture(
      basedRouteHref(base, "files", { namespace: world.org.slug, space }),
      "Scoped Files address",
    );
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
  decorators: [
    (View) => (
      <FrameWebBase.Provider value="/product/team">
        <View />
      </FrameWebBase.Provider>
    ),
  ],
  play: openTaskFiles(
    "Interview follow-ups",
    "T-47",
    "research",
    "/product/team",
  ),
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

const interviewFiles = routePath("files", {
  namespace: world.org.slug,
  space: "research",
});

async function hasNoDraftLink({
  canvasElement,
}: {
  canvasElement: HTMLElement;
}) {
  const page = within(canvasElement.ownerDocument.body);
  await expect(
    await page.findByText("Sent 9 of 14", { exact: true }),
  ).toBeVisible();
  await expect(
    page.queryByRole("link", { name: /Interview follow-ups/u }),
  ).not.toBeInTheDocument();
  await expect(
    page.queryByRole("heading", { name: "Result so far" }),
  ).not.toBeInTheDocument();
}

export const DifferentTaskFiles: Story = {
  name: "Draft link for a different task is withheld",
  args: { state: "working", draftAddress: interviewFiles + "?task=T-41" },
  play: hasNoDraftLink,
};

export const UnfilteredDraftFiles: Story = {
  name: "Unfiltered draft link is withheld",
  args: { state: "working", draftAddress: interviewFiles },
  play: hasNoDraftLink,
};

export const RepeatedTaskFiles: Story = {
  name: "Draft link with a repeated task filter is withheld",
  args: {
    state: "working",
    draftAddress: interviewFiles + "?task=T-47&task=T-47",
  },
  play: hasNoDraftLink,
};

export const OtherSpaceDraftFiles: Story = {
  name: "Draft link to another space is withheld",
  args: {
    state: "working",
    draftAddress:
      routePath("files", { namespace: world.org.slug, space: "ops" }) +
      "?task=T-47",
  },
  play: hasNoDraftLink,
};

export const OtherNamespaceDraftFiles: Story = {
  name: "Draft link to another namespace is withheld",
  args: {
    state: "working",
    draftAddress:
      routePath("files", { namespace: world.me.personal, space: "research" }) +
      "?task=T-47",
  },
  play: hasNoDraftLink,
};

const withoutFiles = new Set(
  [...everySurface].filter((surface) => surface !== "files_page"),
);

export const WithheldDraftFiles: Story = {
  name: "Draft link is withheld when Files is unavailable",
  args: { state: "working" },
  decorators: [
    (View) => (
      <TaskFileScope released={withoutFiles}>
        <View />
      </TaskFileScope>
    ),
  ],
  play: hasNoDraftLink,
};

export const RestrictedDraftFiles: Story = {
  name: "Draft link is withheld when the route is restricted",
  args: { state: "working" },
  decorators: [
    (View) => (
      <TaskFileScope restrictedTo={["task", "tasks", "space"]}>
        <View />
      </TaskFileScope>
    ),
  ],
  play: hasNoDraftLink,
};

function TaskFileScope({
  children,
  ...scope
}: TaskFileRestrictions & { children: ReactNode }) {
  const inherited = useContext(SampleRouteScope);
  return (
    <SampleRouteScope.Provider
      value={intersectSampleRouteScope(inherited, scope)}
    >
      {children}
    </SampleRouteScope.Provider>
  );
}

type TaskFileRestrictions = Parameters<typeof intersectSampleRouteScope>[0];
