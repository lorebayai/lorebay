import type { Meta, StoryObj } from "@storybook/react-vite";
import { Popover } from "./popover";
import { SharePopoverExample } from "./popover.examples";

const meta = {
  title: "Primitives/Popover",
  component: Popover,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  render: (args) => <SharePopoverExample {...args} />,
} satisfies Meta<typeof Popover>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = { tags: ["rtl"] };

export const AnchoredCard: Story = {
  tags: ["rtl"],
  args: { presentation: "popover", defaultOpen: true },
};

export const OpenOnPhone: Story = {
  tags: ["rtl"],
  args: { presentation: "sheet", defaultOpen: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => <SharePopoverExample {...args} phone />,
};

export const Copied: Story = {
  args: AnchoredCard.args,
  render: (args) => <SharePopoverExample {...args} copied />,
};

export const CopiedOnPhone: Story = {
  ...OpenOnPhone,
  render: (args) => <SharePopoverExample {...args} phone copied />,
};

export const Disabled: Story = {
  render: (args) => <SharePopoverExample {...args} disabled />,
};

export const LongContent: Story = {
  args: { presentation: "sheet", defaultOpen: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <SharePopoverExample
      {...args}
      phone
      goal="Müller GmbH vendor payments and cross-border reconciliation exceptions"
      space="Finance and international operations"
      owner="Dana Brooks"
      url="lorebay.example.com/rowanfield/ops/goals/muller-gmbh-vendor-payments-and-cross-border-reconciliation-exceptions"
    />
  ),
};
