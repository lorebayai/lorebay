import { expect, within } from "storybook/test";
import { linkRecord } from "../../../../sample/space-files";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileViewStory } from "../../../../sample/file-view-story";
const meta = {
  title: "Spaces/Files/Link card",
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
export const LinkCard: Story = { ...story("link-card"), name: "Link card" };
export const LinkCardPhone: Story = {
  ...story("link-card", true),
  name: "Link card on a phone",
};
export const LinkReported: Story = {
  ...story("link-reported"),
  name: "Link reported",
};
export const LinkReportedPhone: Story = {
  ...story("link-reported", true),
  name: "Link Reported Phone",
};
export const LinkPins: Story = {
  ...story("link-card"),
  name: "Pin a link card",
};
export const LinkPinsPhone: Story = {
  ...story("link-card", true),
  name: "Pin a link card on a phone",
};

const clipboard = trackClipboardRefusal();
const recorded = linkRecord(false);

export const RecordedLinkCopyRefused: Story = {
  ...story("link-card"),
  name: "Recorded link copy refused",
  beforeEach: clipboard.beforeEach,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", { name: "More link actions" }),
    );
    await userEvent.click(await page.findByText("Copy link"));
    const manual = await page.findByLabelText("Recorded link");
    await expect(manual).toHaveTextContent(recorded.href);
    await expect(clipboard.writes).toEqual([recorded.href]);
    await expect(manual.ownerDocument.getSelection()?.toString()).toBe(
      recorded.href,
    );
  },
};

export const RecordedTextCopyRefused: Story = {
  ...story("link-card"),
  name: "Recorded text copy refused",
  beforeEach: clipboard.beforeEach,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(canvas.getByRole("button", { name: /^Copy as of/ }));
    await userEvent.click(
      await page.findByRole("button", { name: "Copy text" }),
    );
    const manual = await page.findByLabelText("Recorded text");
    const expected = recorded.sampleCopy.join("\n");
    await expect(clipboard.writes).toEqual([expected]);
    await expect(manual.ownerDocument.getSelection()?.toString()).toBe(
      expected,
    );
  },
};

export const ReportAndWithdraw: Story = {
  ...story("link-card"),
  name: "Report and withdraw access on the same recorded link",
  play: async ({ canvas, userEvent }) => {
    const report = canvas.getByRole("button", { name: "I can't open this" });
    await userEvent.click(report);
    const withdraw = await canvas.findByRole("button", {
      name: "Withdraw my report",
    });
    await expect(withdraw).toHaveAttribute("aria-pressed", "true");
    await expect(
      canvas.getByRole("link", { name: /^Open in Google Docs/ }),
    ).toHaveAttribute("href", recorded.href);
    await userEvent.click(withdraw);
    await expect(
      await canvas.findByRole("button", { name: "I can't open this" }),
    ).toHaveAttribute("aria-pressed", "false");
  },
};
