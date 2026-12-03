import type { Meta, StoryObj } from "@storybook/react-vite";
import { PageLoading } from "./page-loading";

const meta = {
  title: "Patterns/PageLoading",
  component: PageLoading,
  tags: ["autodocs"],
  args: { label: "Loading Rowanfield" },
} satisfies Meta<typeof PageLoading>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};
