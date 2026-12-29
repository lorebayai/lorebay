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
  name: "Goal live view chapter row opens inline on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const chapter = canvasElement.querySelector<HTMLButtonElement>(
      '[data-outline-chapter="ch3"] button[aria-expanded]',
    );
    await expect(chapter).not.toBeNull();
    if (!chapter) return;
    await expect(chapter.getBoundingClientRect().height).toBeGreaterThanOrEqual(
      44,
    );
    await userEvent.click(chapter);
    await expect(chapter).toHaveAttribute("aria-expanded", "true");
    await expect(
      page.getByRole("region", { name: "Goal outline" }),
    ).toBeVisible();
  },
};

export const OutlineObjectMenuPhone: Story = {
  name: "Goal live view object opens details on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const nowTrigger =
      canvasElement.querySelector<HTMLButtonElement>("[data-story-now]");
    if (nowTrigger && nowTrigger.getAttribute("aria-expanded") !== "true") {
      await userEvent.click(nowTrigger);
    }
    const row = await page.findByRole("button", { name: /Launch card print/u });
    await expect(row.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
    await userEvent.click(row);
    const panel = await page.findByRole("dialog");
    await expect(panel).toBeVisible();
  },
};
