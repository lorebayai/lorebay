import { EnlargedText, rightToLeft } from "@lorebay/ui/story-data";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { routePath } from "../../../../routes";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import { sampleBases } from "../../../../sample/ways-in";
import { FrameWebBase } from "../../../../shell/app-frame";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { allFiles, taskOf } from "../../../../sample/space-files-data";
import { PinnedSpaceFilesStory } from "../../../../sample/space-files-story";
import { fileNameKind } from "../../tasks/task-page/files-model";
import { FilesListView } from "./files-list-view";
const meta = {
  title: "Spaces/Files/Files page",
  component: PinnedSpaceFilesStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof PinnedSpaceFilesStory>;
export default meta;
type Story = StoryObj<typeof meta>;
function story(state: string, phone = false): Story {
  return {
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}
export const Conflict: Story = { ...story("conflict"), name: "Layout changed" };
export const ConflictPhone: Story = {
  ...story("conflict", true),
  name: "Layout changed on a phone",
};
export const Contributor: Story = {
  ...story("empty"),
  name: "Contributor",
};
export const ContributorPhone: Story = {
  ...story("empty", true),
  name: "Contributor on a phone",
};
export const Default: Story = { ...story("default"), name: "Results shelf" };
export const DefaultPhone: Story = {
  ...story("default", true),
  tags: ["rtl"],
  name: "Results shelf on a phone",
};
export const DefaultPhoneLargeText: Story = {
  ...story("default", true),
  name: "Results shelf large text on a phone",
  render: (args) => (
    <EnlargedText>
      <PinnedSpaceFilesStory {...args} />
    </EnlargedText>
  ),
};
export const DefaultSideways: Story = {
  ...story("default"),
  name: "Results shelf held sideways",
  globals: { viewport: { value: "phoneLandscape", isRotated: false } },
};
export const Editing: Story = { ...story("editing"), name: "Editing" };
export const EditingPhone: Story = {
  ...story("editing", true),
  name: "Editing on a phone",
};
export const Gallery: Story = { ...story("gallery"), name: "Widget gallery" };
export const GalleryPhone: Story = {
  ...story("gallery", true),
  name: "Widget gallery on a phone",
};
async function addDraftsAndLargest(canvasElement: HTMLElement) {
  const page = within(canvasElement.ownerDocument.body);
  await userEvent.click(
    await page.findByRole("button", { name: "Add widget" }),
  );
  let dialog = await page.findByRole("dialog", { name: "Add a widget" });
  await userEvent.click(
    await within(dialog).findByRole("button", { name: "Agents" }),
  );
  await userEvent.click(
    await within(dialog).findByRole("button", {
      name: "Add Drafts to the Files page",
    }),
  );
  await waitFor(() =>
    expect(page.queryByRole("dialog", { name: "Add a widget" })).toBeNull(),
  );
  await userEvent.click(
    await page.findByRole("button", { name: "Add widget" }),
  );
  dialog = await page.findByRole("dialog", { name: "Add a widget" });
  await userEvent.click(
    await within(dialog).findByRole("button", { name: "Upkeep" }),
  );
  await userEvent.click(
    await within(dialog).findByRole("button", {
      name: "Add Largest files to the Files page",
    }),
  );
  await waitFor(() =>
    expect(page.queryByRole("dialog", { name: "Add a widget" })).toBeNull(),
  );
  await expect(page.getAllByRole("button", { name: /^Remove /u })).toHaveLength(
    2,
  );
  await expect(
    page.getByRole("button", { name: "Remove Drafts" }),
  ).toBeInTheDocument();
  await expect(
    page.getByRole("button", { name: "Remove Largest files" }),
  ).toBeInTheDocument();
  await expect(
    page.queryByRole("button", { name: "Size of Drafts" }),
  ).toBeNull();
  await expect(
    page.queryByRole("button", { name: "Size of Largest files" }),
  ).toBeNull();
}
export const TwoWidgetsAdded: Story = {
  ...story("editing"),
  name: "Two widgets added",
  async play({ canvasElement }) {
    await addDraftsAndLargest(canvasElement);
  },
};
export const TwoWidgetsAddedPhone: Story = {
  ...story("editing", true),
  name: "Two widgets added on a phone",
  async play({ canvasElement }) {
    await addDraftsAndLargest(canvasElement);
  },
};
export const WidgetLimit: Story = {
  ...story("limit"),
  name: "Widget limit",
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("dialog", { name: "Add a widget" });
    await expect(within(dialog).getByRole("status")).toHaveTextContent(
      "A Files page holds up to 12 widgets. Remove one to add another.",
    );
    const add = await within(dialog).findByRole("button", {
      name: "Add Kinds to the Files page",
    });
    await expect(add).toHaveAttribute("aria-disabled", "true");
  },
};
export const WidgetLimitPhone: Story = {
  ...story("limit", true),
  name: "Widget limit on a phone",
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("dialog", { name: "Add a widget" });
    await expect(within(dialog).getByRole("status")).toHaveTextContent(
      "A Files page holds up to 12 widgets. Remove one to add another.",
    );
    const add = await within(dialog).findByRole("button", {
      name: "Add Kinds to the Files page",
    });
    await expect(add).toHaveAttribute("aria-disabled", "true");
  },
};
export const AddedWidgets: Story = {
  ...story("added-saved"),
  name: "Added widgets",
};
export const AddedWidgetsPhone: Story = {
  ...story("added-saved", true),
  name: "Added widgets on a phone",
};
export const Empty: Story = { ...story("empty"), name: "Empty" };
export const EmptyPhone: Story = {
  ...story("empty", true),
  name: "Empty on a phone",
};
export const EmptyViewer: Story = {
  ...story("empty-viewer"),
  name: "Empty · Viewer",
};
export const EmptyViewerPhone: Story = {
  ...story("empty-viewer", true),
  name: "Empty · Viewer on a phone",
};
export const EvidenceAccess: Story = {
  ...story("evidence-access"),
  name: "Evidence access",
};
export const EvidenceAccessPhone: Story = {
  ...story("evidence-access", true),
  name: "Evidence access on a phone",
};
export const LayoutRace: Story = {
  ...story("layout-race"),
  name: "A lead saves while editing",
};
export const LayoutRacePhone: Story = {
  ...story("layout-race", true),
  name: "A lead saves while editing on a phone",
};
export const Loading: Story = { ...story("loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading on a phone",
};
export const NoAccess: Story = { ...story("no-access"), name: "No access" };
export const NoAccessPhone: Story = {
  ...story("no-access", true),
  name: "No access on a phone",
};
export const NotFound: Story = { ...story("not-found"), name: "Not found" };
export const NotFoundPhone: Story = {
  ...story("not-found", true),
  name: "Not found on a phone",
};
export const Offline: Story = { ...story("offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline on a phone",
};
export const Phone: Story = {
  ...story("phone", true),
  name: "Phone on a phone",
};
export const PinOld: Story = { ...story("pin-old"), name: "Pinned version" };
export const PinOldPhone: Story = {
  ...story("pin-old", true),
  name: "Pinned version on a phone",
};
export const ReadOnly: Story = {
  ...story("read-only"),
  name: "Read-only hold",
};
export const ReadOnlyPhone: Story = {
  ...story("read-only", true),
  name: "Read-only hold on a phone",
};
export const ReadOnlyMember: Story = {
  ...story("read-only-member"),
  name: "Read-only hold · member",
};
export const ReadOnlyMemberPhone: Story = {
  ...story("read-only-member", true),
  name: "Read-only hold · member on a phone",
};
export const ReadOnlyViewer: Story = {
  ...story("read-only-viewer"),
  name: "Read-only hold · viewer",
};
export const ReadOnlyViewerPhone: Story = {
  ...story("read-only-viewer", true),
  name: "Read-only hold · viewer on a phone",
};
export const Review: Story = { ...story("review"), name: "Review result" };
export const ReviewPhone: Story = {
  ...story("review", true),
  name: "Review result on a phone",
};
export const ReviewOther: Story = {
  ...story("review-other"),
  name: "Review belongs to Priya",
};
export const ReviewOtherPhone: Story = {
  ...story("review-other", true),
  name: "Review belongs to Priya on a phone",
};
export const Viewer: Story = { ...story("empty-viewer"), name: "Viewer" };
export const ViewerPhone: Story = {
  ...story("empty-viewer", true),
  name: "Viewer on a phone",
};
export const WidgetFailed: Story = {
  ...story("widget-failed"),
  name: "Widget retry",
};
export const WidgetFailedPhone: Story = {
  ...story("widget-failed", true),
  name: "Widget retry on a phone",
};
export const WorstCase: Story = { ...story("worst-case"), name: "Worst case" };
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "Worst case on a phone",
};
export const FilesPage: Story = { ...story("default"), name: "Files page" };
export const FilesPageEmpty: Story = {
  ...story("empty"),
  name: "Files page, empty",
};
export const PhoneTheFilesPage: Story = {
  ...story("phone", true),
  name: "Phone, the Files page",
};
export const EmptyLead: Story = { ...story("empty-lead"), name: "Lead" };
export const EmptyLeadPhone: Story = {
  ...story("empty-lead", true),
  name: "Lead on a phone",
};
export const PinnedLink: Story = {
  ...story("pinned-link"),
  name: "Pinned link at its card",
};
export const PinnedLinkPhone: Story = {
  ...story("pinned-link", true),
  name: "Pinned link at its card on a phone",
};

const clipboard = trackClipboardRefusal();
const mountedBase = "/preview/team";

export const EmptyFilesPromptCopyRefused: Story = {
  ...story("empty"),
  name: "File prompt copy refused",
  beforeEach: clipboard.beforeEach,
  render: (args) => (
    <FrameWebBase.Provider value={mountedBase}>
      <PinnedSpaceFilesStory {...args} />
    </FrameWebBase.Provider>
  ),
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Copy a prompt for your agent" }),
    );
    const manual = await canvas.findByLabelText("File prompt");
    const link = new URL(
      mountedBase + routePath("space_link", { token: "5pg7cm3w" }),
      sampleBases.web,
    );
    const expected = `Add a file to a task in crew-launch: ${link.href}`;
    await expect(clipboard.writes).toEqual([expected]);
    await expect(manual.ownerDocument.getSelection()?.toString()).toBe(
      expected,
    );
  },
};

export const ContributorWithFiles: Story = {
  ...story("contributor"),
  name: "Files with Contributor access",
};

export const ContributorWithFilesPhone: Story = {
  ...story("contributor", true),
  name: "Files with Contributor access on a phone",
};

export const ViewerWithFiles: Story = {
  ...story("viewer"),
  name: "Files with Viewer access",
};

export const ViewerWithFilesPhone: Story = {
  ...story("viewer", true),
  name: "Files with Viewer access on a phone",
};

export const OwnerLayout: Story = {
  ...story("default"),
  name: "Edit the Files layout as an Owner",
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Edit layout" }));
    await expect(
      await canvas.findByRole("heading", { name: "Edit layout" }),
    ).toBeVisible();
  },
};

export const ViewerWithoutFileActions: Story = {
  ...story("empty-viewer"),
  name: "Empty Files stays read-only for a Viewer",
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("heading", { name: "Files" })).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "Copy a prompt for your agent" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: "Trim older versions" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: "Edit layout" }),
    ).not.toBeInTheDocument();
  },
};

export const EditMovedPhone: Story = {
  ...story("editing", true),
  name: "Editing · a widget moved on a phone",
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("dialog", { name: "Edit layout" });
    await userEvent.click(
      await within(dialog).findByRole("button", {
        name: "Move Latest results down",
      }),
    );
    const list = within(dialog).getByRole("list", { name: "Widgets" });
    await expect(within(list).getAllByRole("listitem")[1]).toHaveTextContent(
      "Latest results",
    );
  },
};

function FewFilesPreview({
  phone = false,
  long = false,
  rtl = false,
}: {
  phone?: boolean;
  long?: boolean;
  rtl?: boolean;
}) {
  const sample = allFiles(false, false).slice(0, 3);
  const rows = sample.map((item, index) => {
    const task = taskOf(item);
    const waiting = item.review === "to-review";
    const title = rtl
      ? (rightToLeft.quotes[index % rightToLeft.quotes.length] ?? item.filename)
      : long && index === 1
        ? `${item.filename} — quarterly-deliverables-review-archive-v2026-11-25-final-export.pdf`
        : item.filename;
    return {
      id: item.id,
      title,
      description: [task.title, task.agent].filter(Boolean).join(" · "),
      cover: {
        kind:
          item.kind === "link"
            ? ("link" as const)
            : fileNameKind(item.filename),
      },
      mark: waiting ? "To review" : undefined,
      markTone: waiting ? ("to-review" as const) : undefined,
      onOpen: () => {},
    };
  });
  return (
    <FilesListView
      spaceId="crew"
      count={`${String(rows.length)} files`}
      rows={rows}
      phone={phone}
    />
  );
}

export const FewFiles: Story = {
  name: "Files page, a few files",
  render: () => <FewFilesPreview />,
};

export const FewFilesPhone: Story = {
  ...FewFiles,
  tags: ["rtl"],
  name: "Files page, a few files on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <FewFilesPreview phone long />,
};

export const FewFilesPhoneRtl: Story = {
  ...FewFiles,
  name: "Files page, a few files right-to-left on a phone",
  globals: { viewport: { value: "phone", isRotated: false }, direction: "rtl" },
  render: () => <FewFilesPreview phone rtl />,
};

export const FewFilesPhoneLargeText: Story = {
  ...FewFiles,
  name: "Files page, a few files large text on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <EnlargedText>
      <FewFilesPreview phone long />
    </EnlargedText>
  ),
};
