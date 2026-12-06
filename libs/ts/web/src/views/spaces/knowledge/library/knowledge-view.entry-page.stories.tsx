import { expect, within } from "storybook/test";
import { routePath } from "../../../../routes";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import { sampleBases } from "../../../../sample/ways-in";
import { FrameWebBase } from "../../../../shell/app-frame";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { KnowledgeStory } from "../../../../sample/knowledge-story";
const meta = {
  title: "Spaces/Knowledge/Entry page/Library entry",
  component: KnowledgeStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof KnowledgeStory>;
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
export const EntryPage: Story = { ...story("reference"), name: "Entry page" };
export const EntryPagePhone: Story = {
  ...story("reference", true),
  name: "Entry page on a phone",
};
export const Rule: Story = { ...story("rule"), name: "Rule entry" };
export const RulePhone: Story = {
  ...story("rule", true),
  name: "Rule entry on a phone",
};
export const Entry: Story = {
  ...story("entry"),
  name: "Changes waiting on an entry",
};
export const EntryPhone: Story = {
  ...story("entry", true),
  name: "Changes waiting on an entry on a phone",
};
export const Proposed: Story = { ...story("proposed"), name: "Proposed Rule" };
export const ProposedPhone: Story = {
  ...story("proposed", true),
  name: "Proposed Rule on a phone",
};
export const Broken: Story = { ...story("broken"), name: "Broken links" };
export const BrokenPhone: Story = {
  ...story("broken", true),
  name: "Broken links on a phone",
};
export const Overdue: Story = {
  ...story("overdue"),
  name: "Review date passed",
};
export const OverduePhone: Story = {
  ...story("overdue", true),
  name: "Review date passed on a phone",
};
export const ViewerEntry: Story = {
  ...story("viewer-entry"),
  name: "Viewer · a change is waiting",
};
export const ViewerEntryPhone: Story = {
  ...story("viewer-entry", true),
  name: "Viewer · a change is waiting on a phone",
};
export const Removed: Story = { ...story("removed"), name: "Removed entry" };
export const RemovedPhone: Story = {
  ...story("removed", true),
  name: "Removed entry on a phone",
};

const clipboard = trackClipboardRefusal();

function shortLinkRefusal(base: string): Story {
  return {
    ...story("reference"),
    beforeEach: clipboard.beforeEach,
    render: (args) => (
      <FrameWebBase.Provider value={base}>
        <KnowledgeStory {...args} />
      </FrameWebBase.Provider>
    ),
    play: async ({ canvas, canvasElement, userEvent }) => {
      const page = within(canvasElement.ownerDocument.body);
      await userEvent.click(
        canvas.getByRole("button", { name: "More for Annual billing" }),
      );
      await userEvent.click(
        await page.findByRole("menuitem", { name: "Copy link" }),
      );
      const manual = await page.findByLabelText("Text to copy");
      const expected = new URL(
        base + routePath("knowledge_link", { token: "9wx5hs3b" }),
        sampleBases.web,
      ).href;
      await expect(clipboard.writes).toEqual([expected]);
      await expect(manual.ownerDocument.getSelection()?.toString()).toBe(
        expected,
      );
    },
  };
}

export const EntryCopyRefused: Story = {
  ...shortLinkRefusal(""),
  name: "Published entry copy refused",
};

export const MountedEntryCopyRefused: Story = {
  ...shortLinkRefusal("/preview/team"),
  name: "Published entry copy refused at a nested mount",
};
