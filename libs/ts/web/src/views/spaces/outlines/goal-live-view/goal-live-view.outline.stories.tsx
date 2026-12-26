import { storyTranslator } from "../../../../../.storybook/translator";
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
  async play({ canvasElement, globals }) {
    const t = storyTranslator(globals);
    const page = within(canvasElement.ownerDocument.body);
    const trigger = await page.findByTestId("outline-actions-ch4");
    await expect(trigger.getBoundingClientRect().height).toBeGreaterThanOrEqual(
      44,
    );
    await userEvent.click(trigger);
    const sheet = within(
      await page.findByRole("dialog", {
        name: "Checking launch copy against the plan sheet",
      }),
    );
    const allRecords = await sheet.findByTestId("outline-all-records");
    await expect(
      allRecords.getBoundingClientRect().height,
    ).toBeGreaterThanOrEqual(44);
    await expect(allRecords).toHaveAccessibleName(
      t("web.outlines.menu.openChapter"),
    );
    await expect(sheet.getByTestId("outline-open-plan")).toHaveAccessibleName(
      t("web.goalOutlines.menu.openPlan"),
    );
    await expect(
      sheet.getByTestId("outline-previous-chapter"),
    ).toHaveAccessibleName(t("web.outlines.menu.previousChapter"));
    await expect(
      sheet.getByTestId("outline-chapter-notes"),
    ).toHaveAccessibleName(t("web.outlines.menu.notes", { count: 1 }));
  },
};

export const OutlineObjectMenuPhone: Story = {
  name: "Goal live view object menu on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement, globals }) {
    const t = storyTranslator(globals);
    const page = within(canvasElement.ownerDocument.body);
    const trigger = await page.findByTestId("outline-actions-t-43");
    await expect(trigger.getBoundingClientRect().height).toBeGreaterThanOrEqual(
      44,
    );
    await userEvent.click(trigger);
    const sheet = within(
      await page.findByRole("dialog", { name: "Help center page" }),
    );
    const openDetails = await sheet.findByTestId("outline-open-details");
    await expect(openDetails).toHaveAccessibleName(
      t("web.outlines.menu.openDetails"),
    );
    await expect(
      openDetails.getBoundingClientRect().height,
    ).toBeGreaterThanOrEqual(44);
    await expect(sheet.getByTestId("outline-open-task")).toHaveAccessibleName(
      t("web.goalOutlines.menu.openTask"),
    );
    await expect(
      sheet.getByTestId("outline-suggest-task"),
    ).toHaveAccessibleName(
      t("web.outlines.menu.suggestTo", { agent: "\u2068Harbor\u2069" }),
    );
  },
};

export const OutlineWaitingTaskMenuPhone: Story = {
  name: "Goal live view waiting task menu on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement, globals }) {
    const t = storyTranslator(globals);
    const page = within(canvasElement.ownerDocument.body);
    const trigger = await page.findByTestId("outline-actions-t-print");
    await userEvent.click(trigger);
    const sheet = within(
      await page.findByRole("dialog", { name: "Launch card print" }),
    );
    await expect(
      sheet.getByTestId("outline-suggest-task"),
    ).toHaveAccessibleName(
      t("web.outlines.menu.suggestTo", { agent: "\u2068Tide\u2069" }),
    );
    const openDetails = sheet.getByTestId("outline-open-details");
    await expect(
      openDetails.getBoundingClientRect().height,
    ).toBeGreaterThanOrEqual(44);
    await userEvent.click(openDetails);
    const panel = within(
      await page.findByRole("dialog", { name: "Launch card print" }),
    );
    await expect(
      await panel.findByTestId("goal-record-open-task"),
    ).toHaveAccessibleName(t("web.goalOutlines.menu.openTask"));
  },
};
