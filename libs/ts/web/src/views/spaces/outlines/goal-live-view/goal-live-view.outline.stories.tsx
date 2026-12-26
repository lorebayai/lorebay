import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, userEvent, within } from "storybook/test";
import { GoalLiveStory } from "../../../../sample/goal-live-story";

const meta = {
  title: "Spaces/Live views/Outline/Goal live view",
  component: GoalLiveStory,
  parameters: { layout: "fullscreen" },
  args: { state: "after" },
} satisfies Meta<typeof GoalLiveStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Outline: Story = {
  name: "Goal live view outline",
  args: { state: "outline" },
};

export const OutlinePhone: Story = {
  name: "Goal live view outline on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OutlineChapterMenuPhone: Story = {
  name: "Goal live view chapter menu on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const trigger = await page.findByRole("button", {
      name: "Actions for \u2068Checking launch copy against the plan sheet\u2069",
    });
    await expect(trigger.getBoundingClientRect().height).toBeGreaterThanOrEqual(
      44,
    );
    await userEvent.click(trigger);
    const sheet = within(
      await page.findByRole("dialog", {
        name: "Checking launch copy against the plan sheet",
      }),
    );
    const allRecords = await sheet.findByRole("button", {
      name: "All records",
    });
    await expect(
      allRecords.getBoundingClientRect().height,
    ).toBeGreaterThanOrEqual(44);
    await expect(
      sheet.getByRole("button", { name: "Open plan" }),
    ).toBeVisible();
    await expect(
      sheet.getByRole("button", { name: "Previous chapter" }),
    ).toBeVisible();
    await expect(sheet.getByRole("button", { name: "1 note" })).toBeVisible();
  },
};

export const OutlineObjectMenuPhone: Story = {
  name: "Goal live view object menu on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const trigger = await page.findByRole("button", {
      name: "Actions for \u2068Help center page\u2069",
    });
    await expect(trigger.getBoundingClientRect().height).toBeGreaterThanOrEqual(
      44,
    );
    await userEvent.click(trigger);
    const sheet = within(
      await page.findByRole("dialog", { name: "Help center page" }),
    );
    const openDetails = await sheet.findByRole("button", {
      name: "Open details",
    });
    await expect(
      openDetails.getBoundingClientRect().height,
    ).toBeGreaterThanOrEqual(44);
    await expect(
      sheet.getByRole("button", { name: "Open task" }),
    ).toBeVisible();
    await expect(
      sheet.getByRole("button", { name: "Suggest to \u2068Harbor\u2069" }),
    ).toBeVisible();
  },
};

export const OutlineWaitingTaskMenuPhone: Story = {
  name: "Goal live view waiting task menu on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const trigger = await page.findByRole("button", {
      name: "Actions for \u2068Launch card print\u2069",
    });
    await userEvent.click(trigger);
    const sheet = within(
      await page.findByRole("dialog", { name: "Launch card print" }),
    );
    await expect(
      sheet.getByRole("button", { name: "Suggest to \u2068Tide\u2069" }),
    ).toBeVisible();
    const openDetails = sheet.getByRole("button", { name: "Open details" });
    await expect(
      openDetails.getBoundingClientRect().height,
    ).toBeGreaterThanOrEqual(44);
    await userEvent.click(openDetails);
    const panel = within(
      await page.findByRole("dialog", { name: "Launch card print" }),
    );
    await expect(
      await panel.findByRole("link", { name: "Open task" }),
    ).toBeVisible();
  },
};
