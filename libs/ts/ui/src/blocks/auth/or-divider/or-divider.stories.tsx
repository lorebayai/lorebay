import type { Meta, StoryObj } from "@storybook/react-vite";
import { OrDivider } from "./or-divider";

const meta = {
  title: "Blocks/Auth/OrDivider",
  component: OrDivider,
  tags: ["autodocs"],
  decorators: [
    (Story) => (
      <div
        style={{ maxWidth: "var(--auth-panel-width)", marginInline: "auto" }}
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof OrDivider>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  args: { children: "or" },
};

export const LongContent: Story = {
  args: { children: "or continue with your email address" },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};
