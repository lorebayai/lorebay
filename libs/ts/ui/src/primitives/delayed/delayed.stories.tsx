import type { Meta, StoryObj } from "@storybook/react-vite";
import { Delayed } from "./delayed";
import { Skeleton } from "../skeleton";
const meta = {
  title: "Primitives/Delayed",
  component: Delayed,
  tags: ["autodocs"],
} satisfies Meta<typeof Delayed>;
export default meta;
type Story = StoryObj<typeof meta>;
export const SkeletonAfterDelay: Story = {
  render: (args) => (
    <Delayed {...args}>
      <Skeleton shape="block" />
    </Delayed>
  ),
};
export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
  ...SkeletonAfterDelay,
};
