import { expect, userEvent, within } from "storybook/test";
import { requiredFixture } from "../../../../sample/required-fixture";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { taskLiveSample } from "../../../../sample/task-live";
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

const quietScene = {
  ...taskLiveSample("outline"),
  status: "Quiet" as const,
  quietWords: "Quiet for 20 minutes",
};

export const OutlineQuiet: Story = {
  name: "Task live view outline quiet",
  args: {
    state: "outline",
    scene: quietScene,
    askSponsor: {
      label: "Ask Elena Ortiz",
      onClick: () => undefined,
    },
  },
};

export const OutlineQuietPhone: Story = {
  name: "Task live view outline quiet on a phone",
  args: {
    state: "outline",
    phone: true,
    scene: quietScene,
    askSponsor: {
      label: "Ask Elena Ortiz",
      onClick: () => undefined,
    },
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OutlineChapterMenuPhone: Story = {
  name: "Task live view chapter menu on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const nowTrigger =
      canvasElement.querySelector<HTMLElement>("[data-story-now]");
    await expect(nowTrigger).not.toBeNull();
    if (nowTrigger) await userEvent.click(nowTrigger);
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
    const menu = await page.findByRole("button", {
      name: "Live view options",
    });
    await userEvent.click(menu);
    const filesAction = await page.findByRole("button", {
      name: /^Files$/u,
    });
    await userEvent.click(filesAction);
    const dialog = await page.findByRole("dialog");
    const openFile = await within(dialog).findByRole("button", {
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
