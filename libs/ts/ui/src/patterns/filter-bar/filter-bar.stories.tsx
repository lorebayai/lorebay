import type { Meta, StoryObj } from "@storybook/react-vite";
import { FilterExample, SingleChoiceExample } from "./filter-bar.examples";

const meta = {
  title: "Patterns/FilterBar",
  component: FilterExample,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof FilterExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const LabeledChips: Story = {};
export const WorstCase: Story = { args: { scenario: "worst" } };
export const Empty: Story = { args: { scenario: "empty" } };
export const PhoneClosed: Story = { args: { scenario: "staged" } };
export const OpenOnPhone: Story = {
  args: { scenario: "staged", defaultOpen: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneIcon: Story = {
  args: { scenario: "staged", triggerLabel: "" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SingleChoice: Story = { render: () => <SingleChoiceExample /> };
export const SingleChoiceOnPhone: Story = {
  render: () => <SingleChoiceExample staged />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
