import type { Meta, StoryObj } from "@storybook/react-vite";
import { Card, CardTitle } from "../../primitives/card";
import { CapabilityLine } from "./capability-line";

const meta = {
  title: "Patterns/CapabilityLine",
  component: CapabilityLine,
  tags: ["autodocs"],
  args: {
    cause: "read-only",
    children: "This folder is read-only. You can still open its files.",
  },
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "var(--space-reading-max)" }}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof CapabilityLine>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Unsupported: Story = {
  args: {
    cause: "unsupported",
    children: "This server doesn't support previews.",
  },
};

export const ReadOnly: Story = {};

export const InPlaceOfActions: Story = {
  render: (args) => (
    <Card>
      <CardTitle>Quarterly reports</CardTitle>
      <CapabilityLine {...args} />
    </Card>
  ),
};

export const LongReasonPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: {
    children:
      "This folder is read-only because the reports are part of a closed review. You can still open the files, download copies, or follow links to the sources cited in each report.",
  },
};

export const Dark: Story = {
  globals: { theme: "dark" },
};

export const RightToLeft: Story = {
  render: (args) => (
    <div dir="rtl">
      <CapabilityLine {...args} />
    </div>
  ),
};
