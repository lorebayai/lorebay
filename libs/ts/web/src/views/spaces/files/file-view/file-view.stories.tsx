import { expect, within } from "storybook/test";
import { KnowledgeEntryStory } from "../../../../sample/knowledge-entry-story";
import { fileHref } from "../../../../sample/space-files";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import { FrameWebBase } from "../../../../shell/app-frame";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileViewStory } from "../../../../sample/file-view-story";
const meta = {
  title: "Spaces/Files/File view/File record",
  component: FileViewStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof FileViewStory>;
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
export const Default: Story = { ...story("default"), name: "File view" };
export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Crew FAQ on a phone",
};
export const Hidden: Story = {
  ...story("hidden"),
  name: "Hidden text in a file",
};
export const HiddenPhone: Story = {
  ...story("hidden", true),
  name: "Hidden text in a file on a phone",
};
export const NotScanned: Story = {
  ...story("not-scanned"),
  name: "Not Scanned",
};
export const NotScannedPhone: Story = {
  ...story("not-scanned", true),
  name: "Not Scanned Phone",
};
export const Preparing: Story = { ...story("preparing"), name: "Preparing" };
export const PreparingPhone: Story = {
  ...story("preparing", true),
  name: "Preparing on a phone",
};
export const NoPreview: Story = { ...story("no-preview"), name: "No preview" };
export const NoPreviewPhone: Story = {
  ...story("no-preview", true),
  name: "No preview on a phone",
};
export const OlderVersion: Story = {
  ...story("older-version"),
  name: "Older file version",
};
export const OlderVersionPhone: Story = {
  ...story("older-version", true),
  name: "Older file version on a phone",
};
export const Compare: Story = {
  ...story("compare"),
  name: "Compare two versions",
};
export const ComparePhone: Story = {
  ...story("compare", true),
  name: "Compare two versions on a phone",
};
export const ComparePicture: Story = {
  ...story("compare-picture"),
  name: "Compare pictures",
};
export const ComparePicturePhone: Story = {
  ...story("compare-picture", true),
  name: "Compare pictures on a phone",
};
export const Attached: Story = {
  ...story("attached"),
  name: "A file people attached",
};
export const AttachedPhone: Story = {
  ...story("attached", true),
  name: "Attached Phone",
};
export const DeleteVersion: Story = {
  ...story("delete-version"),
  name: "Delete a file version",
};
export const DeleteVersionPhone: Story = {
  ...story("delete-version", true),
  name: "Delete a file version on a phone",
};
export const RemoveAttachment: Story = {
  ...story("remove-attachment"),
  name: "Remove Attachment",
};
export const RemoveAttachmentPhone: Story = {
  ...story("remove-attachment", true),
  name: "Remove an attachment on a phone",
};
export const PhoneView: Story = { ...story("phone"), name: "Crew FAQ" };
export const PhoneViewPhone: Story = {
  ...story("phone", true),
  name: "Phone, a file on a phone",
};
export const Loading: Story = { ...story("loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading on a phone",
};
export const NotFound: Story = { ...story("not-found"), name: "Not found" };
export const NotFoundPhone: Story = {
  ...story("not-found", true),
  name: "Not found on a phone",
};
export const NoAccess: Story = { ...story("no-access"), name: "No access" };
export const NoAccessPhone: Story = {
  ...story("no-access", true),
  name: "No access on a phone",
};
export const Offline: Story = { ...story("offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline on a phone",
};
export const ReadOnly: Story = {
  ...story("read-only"),
  name: "Read-only space",
};
export const ReadOnlyPhone: Story = {
  ...story("read-only", true),
  name: "Read-only space on a phone",
};
export const WorstCase: Story = { ...story("worst-case"), name: "Worst case" };
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "Worst case on a phone",
};
export const Pins: Story = {
  ...story("older-version"),
  name: "Pin a physical file version",
};
export const PinsPhone: Story = {
  ...story("older-version", true),
  name: "Pin a physical file version on a phone",
};

export const ProposalFile: Story = {
  name: "A file in an open proposal",
  render: () => <KnowledgeEntryStory state="proposal-file-pin" />,
  play: openProposalFile,
};
export const ProposalFilePhone: Story = {
  ...ProposalFile,
  name: "A file in an open proposal on a phone",
  render: () => <KnowledgeEntryStory state="proposal-file-pin" phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

async function openProposalFile({
  canvas,
  userEvent,
}: Parameters<NonNullable<Story["play"]>>[0]) {
  const attachment = await canvas.findByText("partner-terms.pdf");
  await userEvent.click(attachment);
  await expect(
    await canvas.findByRole("button", { name: "More file actions" }),
  ).toBeVisible();
}

const copy = trackClipboardRefusal();
const comparisonBase = "/preview/team";
const faq = fileHref("crew-faq.md", "T-19");

export const ComparisonCopyRefused: Story = {
  ...story("compare"),
  name: "Comparison link copy refused",
  beforeEach: copy.beforeEach,
  render: (args) => (
    <FrameWebBase.Provider value={comparisonBase}>
      <FileViewStory {...args} />
    </FrameWebBase.Provider>
  ),
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "More file actions" }),
    );
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByText("Copy link"));
    const selected = await page.findByLabelText("File link");
    const expected = new URL(
      comparisonBase + faq + "?compare=1..2",
      selected.ownerDocument.location.origin,
    ).href;
    await expect(selected).toHaveTextContent(expected);
    await expect(copy.writes).toEqual([expected]);
    await expect(selected.ownerDocument.getSelection()?.toString()).toBe(
      expected,
    );
  },
};

export const RestoreTheOlderCopy: Story = {
  ...story("older-version"),
  name: "Restore the selected older file version",
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", { name: "More file actions" }),
    );
    await userEvent.click(await page.findByText("Restore v1…"));
    await userEvent.click(
      await page.findByRole("button", { name: "Restore version" }),
    );
    await expect(await canvas.findByText("Restored v1 as v3")).toBeVisible();
    const file = within(canvas.getByRole("article", { name: "Crew FAQ" }));
    await expect(file.getByText("crew-faq.md")).toBeVisible();
    await expect(file.getByText("Restored from v1")).toBeVisible();
  },
};
