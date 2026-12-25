import { expect, userEvent, within } from "storybook/test";
import { refuseClipboard } from "../../../../sample/story-clipboard";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { TaskStory } from "../../../../sample/task-story";

const meta = {
  title: "Spaces/Tasks/How it got here",
  component: TaskStory,
  parameters: { layout: "fullscreen" },
  args: { state: "review" },
} satisfies Meta<typeof TaskStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const History: Story = {
  name: "How it got here",
  args: { state: "history" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await page.findByRole("button", { name: "Replay actions" });
    await expect(
      page.queryByRole("region", { name: "File view · \u2068Crew FAQ\u2069" }),
    ).not.toBeInTheDocument();
  },
};

export const HistoryPhone: Story = {
  name: "How it got here on a phone",
  args: { state: "history", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const When: Story = {
  name: "When did this appear?",
  args: { state: "when" },
};

export const WhenPhone: Story = {
  name: "When did this appear? on a phone",
  args: { state: "when", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CheckpointNotes: Story = {
  name: "Checkpoints with notes and steps",
  args: { state: "served-checkpoints" },
};

export const CheckpointNotesPhone: Story = {
  name: "Checkpoints with notes and steps on a phone",
  args: { state: "served-checkpoints", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MoreCheckpoints: Story = {
  name: "Last loaded checkpoint, more to load",
  args: { state: "served-more" },
};

export const MoreCheckpointsPhone: Story = {
  name: "Last loaded checkpoint, more to load on a phone",
  args: { state: "served-more", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MoreCheckpointsLoading: Story = {
  name: "More checkpoints loading",
  args: { state: "served-more-loading" },
};

export const MoreCheckpointsLoadingPhone: Story = {
  name: "More checkpoints loading on a phone",
  args: { state: "served-more-loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MoreCheckpointsFailed: Story = {
  name: "More checkpoints didn’t load",
  args: { state: "served-more-failed" },
};

export const MoreCheckpointsFailedPhone: Story = {
  name: "More checkpoints didn’t load on a phone",
  args: { state: "served-more-failed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ManyCheckpoints: Story = {
  name: "20 of 26 checkpoints loaded",
  args: { state: "served-many" },
};

export const ManyCheckpointsPhone: Story = {
  name: "20 of 26 checkpoints loaded on a phone",
  args: { state: "served-many", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CheckpointLinkCopyRefused: Story = {
  name: "Task checkpoint link copy refused",
  args: { state: "history" },
  beforeEach: refuseClipboard,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Replay actions" }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Copy link" }),
    );
    await expect(
      await page.findByLabelText("Checkpoint link to copy by hand"),
    ).toHaveTextContent(/\/rowanfield\/crew\/tasks\/T-19/u);
  },
};

export const CheckpointPromptCopyRefused: Story = {
  name: "Checkpoint follow-up prompt copy refused",
  args: { state: "history" },
  beforeEach: refuseClipboard,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Start a follow-up from here" }),
    );
    await expect(
      await page.findByLabelText("Checkpoint follow-up prompt to copy by hand"),
    ).toHaveTextContent(/Start a follow-up from chapter \d+ of T-19/u);
  },
};
