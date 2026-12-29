import { expect, userEvent, within } from "storybook/test";
import { requiredFixture } from "../../../../sample/required-fixture";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { TaskLiveStory } from "../../../../sample/task-live-story";

const meta = {
  title: "Spaces/Live views/Outline/Task live view",
  component: TaskLiveStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof TaskLiveStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Outline: Story = {
  name: "Task live view outline",
  args: { state: "outline" },
};

export const OutlinePhone: Story = {
  name: "Task live view outline on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OutlineChapterMenuPhone: Story = {
  name: "Task live view chapter menu on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const allRecords = await page.findByRole("button", {
      name: "All records",
    });
    await expect(
      allRecords.getBoundingClientRect().height,
    ).toBeGreaterThanOrEqual(44);
    await expect(
      page.getByRole("button", { name: "Previous chapter" }),
    ).toBeVisible();
  },
};

export const OutlineObjectMenuPhone: Story = {
  name: "Task live view object menu on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const filesToggle = await page.findByRole("button", {
      name: /^Latest files/u,
    });
    await userEvent.click(filesToggle);
    const shelf =
      filesToggle.closest("section, aside, details") ??
      page.getByRole("region", { name: /Latest files/iu });
    const openFile = await within(shelf as HTMLElement).findByRole("button", {
      name: /Crew FAQ/u,
    });
    await userEvent.click(openFile);
    await expect(await page.findByRole("dialog")).toBeVisible();
  },
};

export const TaskHistory: Story = {
  name: "Task history",
  args: { state: "history" },
};

export const TaskHistoryPhone: Story = {
  name: "Task history on a phone",
  args: { state: "history", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const chapterClipboard = trackClipboardRefusal();

export const TaskLiveChapterCopyRefused: Story = {
  name: "Task live view chapter link copy refused",
  args: { state: "history" },
  beforeEach: chapterClipboard.beforeEach,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const history = within(
      await page.findByRole("feed", { name: "Task chapters" }),
    );
    const recent = within(
      requiredFixture(history.getAllByRole("article")[0], "Latest checkpoint"),
    );
    await userEvent.click(recent.getByRole("button", { name: "Copy link" }));
    const fallback = await recent.findByLabelText(
      "Task Live chapter link to copy by hand",
    );
    await expect(fallback).toHaveTextContent(/\/tasks\/T-19\/live\?at=\d+/u);
    await expect(chapterClipboard.writes).toEqual([fallback.textContent]);
  },
};
