import type { ComponentProps } from "react";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import { LinkCardView } from "../link-card/link-card-view";
import { expect, within } from "storybook/test";
import { linkRecord } from "../../../../sample/space-files";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileViewStory } from "../../../../sample/file-view-story";
function LinkFileStory({
  state,
  phone,
}: Pick<ComponentProps<typeof FileViewStory>, "state" | "phone">) {
  const link = linkRecord(state === "link-reported");
  return (
    <FileViewStory
      state={state}
      phone={phone}
      records={[
        {
          id: link.id,
          href: link.recordHref,
          title: link.title,
          filename: link.title,
          kind: link.kind,
          task: link.task,
          versions: [
            {
              number: link.version,
              basis: link.version,
              date: link.date,
              size: "",
              author: link.author,
            },
          ],
        },
      ]}
      recordLink={link}
    />
  );
}
const meta = {
  title: "Spaces/Files/Link card",
  component: LinkFileStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof LinkFileStory>;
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
    const manual = await page.findByText(recorded.href, { selector: "code" });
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

export const StandaloneLink: Story = {
  name: "Recorded link on its own",
  render: () => (
    <LinkCardView
      record={recorded}
      navigation={sampleNavigation(sharedFrame)}
      namespace="rowanfield"
      spaceId="crew"
      spaceSlug="crew"
      phone={false}
      viewer={sharedFrame.viewer.name}
      onReport={() => ({ kind: "refused" })}
      onRetry={() => undefined}
    />
  ),
};

export const LinkReportReadOnly: Story = {
  ...story("read-only"),
  name: "Link reporting in a read-only space",
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("link", { name: /^Open in Google Docs/ }),
    ).toHaveAttribute("href", recorded.href);
    await expect(
      canvas.queryByRole("button", { name: "I can't open this" }),
    ).not.toBeInTheDocument();
  },
};
