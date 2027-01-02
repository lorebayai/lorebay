import { everySurface } from "../../../../sample/frame";
import {
  intersectSampleRouteScope,
  SampleRouteScope,
} from "../../../../sample/sample-destination";
import { IntlProvider, useMessages } from "#translator";
import { expect, userEvent, waitFor, within } from "storybook/test";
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
import {
  drawingTaskFiles,
  longTaskFiles,
  germanUploadMessages,
  taskUploadLayout,
  taskUploadLong,
  taskUploadFull,
  taskUploadAddOnly,
  taskUploadFailed,
  taskUploadReportUnknown,
  taskUploadSecretRefusal,
  taskUploadRenamed,
  taskUploadSending,
} from "../../../../sample/task-uploads";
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

export const FilesAwaitingReview: Story = {
  name: "Files while a result waits for review",
  args: { state: "review" },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const fold = await page.findByRole("button", { name: /^Files\b/u });
    await expect(fold).toHaveAttribute("aria-expanded", "false");
    await expect(fold.closest("aside")).toBeNull();
  },
};

export const FilesAwaitingReviewPhone: Story = {
  name: "Files while a result waits for review on a phone",
  args: { state: "review", phone: true },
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

async function openUploadFiles(canvasElement: HTMLElement) {
  const page = within(canvasElement.ownerDocument.body);
  if (page.queryByRole("list", { name: /^Files$/u })) return page;
  const details = page.queryByRole("button", { name: "See details" });
  if (details) await userEvent.click(details);
  await userEvent.click(await page.findByRole("button", { name: /^Files\b/u }));
  return page;
}

async function showPhoneFiles({
  canvasElement,
}: {
  canvasElement: HTMLElement;
}) {
  await openUploadFiles(canvasElement);
}

async function showUnknownRow({
  canvasElement,
}: {
  canvasElement: HTMLElement;
}) {
  const page = await openUploadFiles(canvasElement);
  await expect(
    await page.findByText("Not clear yet whether this was added"),
  ).toBeVisible();
}

async function showFailureSheet({
  canvasElement,
}: {
  canvasElement: HTMLElement;
}) {
  const page = await openUploadFiles(canvasElement);
  await userEvent.click(
    await page.findByRole("button", {
      name: /More actions for .*signed-catering-quote/u,
    }),
  );
  const sheet = within(
    await page.findByRole("dialog", { name: "signed-catering-quote.pdf" }),
  );
  await expect(
    sheet.getByRole("button", {
      name: /Send again, .*signed-catering-quote/u,
    }),
  ).toBeVisible();
  await expect(
    sheet.getByRole("button", { name: /Remove .*signed-catering-quote/u }),
  ).toBeVisible();
}

export const AddFileButtonState: Story = {
  name: "Add a file",
  args: { state: "working", adding: taskUploadAddOnly },
};

export const AddFileButtonStatePhone: Story = {
  name: "Add a file on a phone",
  args: { state: "working", phone: true, adding: taskUploadAddOnly },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: showPhoneFiles,
};

export const AddFileEmpty: Story = {
  name: "Add a file · Empty",
  args: { state: "working", emptyFiles: true, adding: taskUploadAddOnly },
};

export const AddFileEmptyPhone: Story = {
  name: "Add a file · Empty on a phone",
  args: {
    state: "working",
    phone: true,
    emptyFiles: true,
    adding: taskUploadAddOnly,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvasElement }) => {
    const page = await openUploadFiles(canvasElement);
    await expect(page.getByText("No files yet")).toBeVisible();
  },
};

export const AddFileSending: Story = {
  name: "Add a file · Sending",
  args: { state: "working", adding: taskUploadSending },
};

export const AddFileSendingPhone: Story = {
  name: "Add a file · Sending on a phone",
  args: { state: "working", phone: true, adding: taskUploadSending },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: showPhoneFiles,
};

export const AddFileRenamed: Story = {
  name: "Add a file · Renamed",
  args: { state: "working", adding: taskUploadRenamed },
};

export const AddFileRenamedPhone: Story = {
  name: "Add a file · Renamed on a phone",
  args: { state: "working", phone: true, adding: taskUploadRenamed },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: showPhoneFiles,
};

export const AddFileSecretRefusal: Story = {
  name: "Add a file · Secret refusal",
  args: { state: "working", adding: taskUploadSecretRefusal },
};

export const AddFileSecretRefusalPhone: Story = {
  name: "Add a file · Secret refusal on a phone",
  args: { state: "working", phone: true, adding: taskUploadSecretRefusal },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: showPhoneFiles,
};

export const AddFileFailed: Story = {
  name: "Add a file · Connection failure",
  args: { state: "working", adding: taskUploadFailed },
  play: async ({ canvasElement }) => {
    const page = await openUploadFiles(canvasElement);
    const uploads = within(await page.findByRole("list", { name: /^Files$/u }));
    const row = (name: string) =>
      within(
        requiredFixture(
          uploads
            .getByRole("button", {
              name: (label) =>
                label.startsWith("Remove ") && label.includes(name),
            })
            .closest("li"),
          name,
        ),
      );
    await expect(
      row("signed-catering-quote.pdf").getByRole("button", {
        name: /Send again, .*signed-catering-quote/u,
      }),
    ).toBeVisible();
    await expect(
      row("launch-venue-floorplan.jpg").getByRole("button", {
        name: /Send again, .*launch-venue-floorplan/u,
      }),
    ).toBeVisible();
    const refused = row("launch-film.mov");
    await expect(refused.getByText("Too big")).toBeVisible();
    await expect(
      refused.queryByRole("button", { name: /again/u }),
    ).not.toBeInTheDocument();
  },
};

export const AddFileFailedPhone: Story = {
  name: "Add a file · Connection failure on a phone",
  args: { state: "working", phone: true, adding: taskUploadFailed },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: showFailureSheet,
};

export const AddFileReportUnknown: Story = {
  name: "Add a file · Unknown outcome",
  args: { state: "working", adding: taskUploadReportUnknown },
  play: showUnknownRow,
};

export const AddFileReportUnknownPhone: Story = {
  name: "Add a file · Unknown outcome on a phone",
  args: { state: "working", phone: true, adding: taskUploadReportUnknown },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: showUnknownRow,
};

export const AddFileDoneTask: Story = {
  name: "Add a file · Done task",
  args: { state: "files-person-added", adding: taskUploadAddOnly },
};

export const AddFileDoneTaskPhone: Story = {
  name: "Add a file · Done task on a phone",
  args: { state: "files-person-added", phone: true, adding: taskUploadAddOnly },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddFileWorkingTask: Story = {
  name: "Add a file · Working task",
  args: { state: "working", adding: taskUploadAddOnly },
};

export const AddFileWorkingTaskPhone: Story = {
  name: "Add a file · Working task on a phone",
  args: { state: "working", phone: true, adding: taskUploadAddOnly },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddFileViewer: Story = {
  name: "Add a file · Viewer",
  args: { state: "viewer-result" },
};

export const AddFileViewerPhone: Story = {
  name: "Add a file · Viewer on a phone",
  args: { state: "viewer-result", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

async function checkUploadColumns({
  canvasElement,
}: {
  canvasElement: HTMLElement;
}) {
  const page = await openUploadFiles(canvasElement);
  const list = await page.findByRole("list", { name: /^Files$/u });
  const rows = [...list.querySelectorAll<HTMLElement>(":scope > li")];
  const edges = (elements: Element[]) =>
    new Set(
      elements.map((element) => Math.round(element.getBoundingClientRect().x)),
    );
  const names = rows.flatMap((row) => [
    ...row.querySelectorAll(":scope > span > bdi"),
  ]);
  const buttons = [...list.querySelectorAll('button[aria-label^="Send "]')];
  const ends = rows.flatMap((row) => [
    ...row.querySelectorAll(
      ':scope > button:is([aria-label^="Remove "], [aria-label^="More actions for "], [aria-label^="Download "])',
    ),
  ]);
  await expect(names).toHaveLength(rows.length);
  await expect(edges(names).size).toBe(1);
  if (buttons.length) await expect(edges(buttons).size).toBe(1);
  await expect(ends.length).toBeGreaterThan(0);
  await expect(edges(ends).size).toBe(1);
  await expect(list.scrollWidth).toBeLessThanOrEqual(list.clientWidth);
}

export const UploadLayout: Story = {
  name: "Upload rows",
  args: { state: "working", adding: taskUploadLayout, files: drawingTaskFiles },
  play: checkUploadColumns,
};

export const UploadLayoutPhone: Story = {
  ...UploadLayout,
  name: "Upload rows on a phone",
  args: { ...UploadLayout.args, state: "working", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: checkUploadColumns,
};

export const UploadLong: Story = {
  ...UploadLayout,
  name: "Long upload names",
  args: {
    ...UploadLayout.args,
    state: "working",
    adding: taskUploadLong,
    files: longTaskFiles,
  },
};

export const UploadLongPhone: Story = {
  ...UploadLayoutPhone,
  name: "Long upload names on a phone",
  args: { ...UploadLong.args, state: "working", phone: true },
  decorators: [
    function GermanUploadText(StoryView) {
      const messages = useMessages() as {
        web: { taskFiles: Record<string, string> };
      };
      return (
        <IntlProvider
          locale="de"
          messages={{
            ...messages,
            web: {
              ...messages.web,
              taskFiles: { ...messages.web.taskFiles, ...germanUploadMessages },
            },
          }}
        >
          <StoryView />
        </IntlProvider>
      );
    },
  ],
};

export const UploadFull: Story = {
  ...UploadLayout,
  name: "Ten uploads",
  args: { ...UploadLayout.args, state: "working", adding: taskUploadFull },
};

export const UploadFullPhone: Story = {
  ...UploadLayoutPhone,
  name: "Ten uploads on a phone",
  args: { ...UploadFull.args, state: "working", phone: true },
};

export const UploadActionsPhone: Story = {
  ...UploadLayoutPhone,
  name: "Upload actions on a phone",
  play: showFailureSheet,
};

function InteractiveUploads({ phone }: { phone?: boolean }) {
  const [rows, setRows] = useState(taskUploadLayout.rows);
  return (
    <TaskStory
      state="working"
      phone={phone}
      files={drawingTaskFiles}
      adding={{
        ...taskUploadLayout,
        rows,
        onDismiss: (key) => {
          setRows((current) => current.filter((row) => row.key !== key));
        },
        onRetry: (key) => {
          setRows((current) =>
            current.map((row) =>
              row.key === key ? { ...row, phase: "queued" } : row,
            ),
          );
        },
      }}
    />
  );
}

export const RemoveUploadPhone: Story = {
  ...UploadActionsPhone,
  name: "Remove a failed upload on a phone",
  render: ({ phone }) => <InteractiveUploads phone={phone} />,
  play: async ({ canvasElement }) => {
    const page = await openUploadFiles(canvasElement);
    const failed = await page.findByRole("button", {
      name: /More actions for .*signed-catering-quote/u,
    });
    failed.focus();
    await userEvent.keyboard("{Enter}");
    const sheet = within(
      await page.findByRole("dialog", { name: "signed-catering-quote.pdf" }),
    );
    const remove = sheet.getByRole("button", {
      name: /Remove .*signed-catering-quote/u,
    });
    remove.focus();
    await userEvent.keyboard("{Enter}");
    await expect(
      page.queryByText("signed-catering-quote.pdf"),
    ).not.toBeInTheDocument();
    await waitFor(async () => {
      await expect(
        page.getByRole("button", {
          name: /More actions for .*launch-venue-floorplan/u,
        }),
      ).toHaveFocus();
    });
  },
};

export const RetryUploadPhone: Story = {
  ...UploadActionsPhone,
  name: "Retry a failed upload on a phone",
  render: ({ phone }) => <InteractiveUploads phone={phone} />,
  play: async ({ canvasElement }) => {
    await showFailureSheet({ canvasElement });
    const page = within(canvasElement.ownerDocument.body);
    const retry = page.getByRole("button", {
      name: /Send again, .*signed-catering-quote/u,
    });
    retry.focus();
    await userEvent.keyboard("{Enter}");
    const progress = await page.findByRole("progressbar", {
      name: /Sending .*signed-catering-quote/u,
    });
    await waitFor(() => expect(progress.closest("li")).toHaveFocus());
  },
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

export const FilesPreviewBackPhone: Story = {
  ...FilesMixedPhone,
  name: "Back from a file preview on a phone",
  play: async ({ canvasElement }) => {
    const page = await openUploadFiles(canvasElement);
    const archive = await page.findByRole("button", {
      name: "Launch artwork bundle",
    });
    await userEvent.click(archive);
    const back = await page.findByRole("button", { name: "Back to files" });
    await expect(page.queryByRole("button", { name: /^Back$/u })).toBeNull();
    await userEvent.click(back);
    await waitFor(() => expect(archive).toHaveFocus());
    await userEvent.keyboard("{Enter}");
    await page.findByRole("heading", { name: "Launch artwork bundle" });
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(archive).toHaveFocus());
    await expect(page.getByRole("dialog", { name: /^Files$/u })).toBeVisible();
  },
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
    const drafts = await page.findByRole("button", {
      name: /^Result so far\b/u,
    });
    if (drafts.getAttribute("aria-expanded") !== "true") {
      await userEvent.click(drafts);
    }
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
