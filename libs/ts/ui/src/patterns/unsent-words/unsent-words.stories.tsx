import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, within } from "storybook/test";
import { UnsentWords } from "./unsent-words";

const meta = {
  title: "Patterns/UnsentWords",
  component: UnsentWords,
  tags: ["autodocs"],
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "var(--space-reading-max)" }}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof UnsentWords>;

export default meta;
type Story = StoryObj<typeof meta>;

const sampleMultiLine = [
  "Keep the Q3 refund limits for orders over $500.",
  "Share the summary with the team on Friday once the shipping receipt is attached.",
].join("\n\n");

export const Default: Story = {
  args: {
    words: sampleMultiLine,
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Not sent from this page")).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Copy" })).toBeVisible();
  },
};

export const Blank: Story = {
  args: { words: "   \n  " },
  play: async ({ canvasElement }) => {
    await expect(canvasElement.querySelector("[data-unsent-words]")).toBeNull();
  },
};

export const WithDismiss: Story = {
  args: { words: sampleMultiLine, onDismiss: fn() },
};

export const LongPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: {
    phone: true,
    words: `${sampleMultiLine}\n\n${"Confirm the revised wording and keep the reference link intact before sharing it with the rest of the review team. ".repeat(20)}`,
  },
};

export const Dark: Story = {
  globals: { theme: "dark" },
  args: {
    words: sampleMultiLine,
  },
};

export const RightToLeft: Story = {
  globals: { direction: "rtl" },
  args: {
    words:
      "نحتاج إلى مراجعة المبلغ مع الفريق قبل الموافقة.\n\nيمكنك قراءة الملف الأصلي ومتابعة التغييرات من المساحة المشتركة.",
  },
};
