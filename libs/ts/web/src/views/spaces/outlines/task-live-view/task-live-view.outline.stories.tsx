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
    const trigger = await page.findByRole("button", {
      name: "Actions for \u2068Matched all three files to the plan sheet\u2069",
    });
    await expect(trigger.getBoundingClientRect().height).toBeGreaterThanOrEqual(
      44,
    );
    await userEvent.click(trigger);
    const sheet = within(
      await page.findByRole("dialog", {
        name: "Matched all three files to the plan sheet",
      }),
    );
    const allRecords = await sheet.findByRole("button", {
      name: "All records",
    });
    await expect(
      allRecords.getBoundingClientRect().height,
    ).toBeGreaterThanOrEqual(44);
    await expect(
      sheet.getByRole("button", { name: "Hide records" }),
    ).toBeVisible();
    await expect(
      sheet.getByRole("button", { name: "Previous chapter" }),
    ).toBeVisible();
    await expect(sheet.getByRole("button", { name: "2 notes" })).toBeVisible();
    await expect(
      sheet.getByRole("button", { name: "Latest files" }),
    ).toBeVisible();
  },
};

export const OutlineObjectMenuPhone: Story = {
  name: "Task live view object menu on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const shelf = within(
      await page.findByRole("region", { name: "Latest files" }),
    );
    const trigger = requiredFixture(
      shelf.getAllByRole("button", { name: /^Actions for /u })[0],
      "First file menu trigger",
    );
    await expect(trigger.getBoundingClientRect().height).toBeGreaterThanOrEqual(
      44,
    );
    await userEvent.click(trigger);
    const sheet = within(await page.findByRole("dialog"));
    const openDetails = await sheet.findByRole("button", {
      name: "Open details",
    });
    await expect(
      openDetails.getBoundingClientRect().height,
    ).toBeGreaterThanOrEqual(44);
    await expect(
      sheet.getByRole("button", { name: "View result" }),
    ).toBeVisible();
    await expect(
      sheet.getByRole("button", { name: "Latest files" }),
    ).toBeVisible();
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
