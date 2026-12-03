import type { Meta, StoryObj } from "@storybook/react-vite";
import { SegmentedControl, SegmentedControlItem } from "./segmented-control";
import { Field, FieldLabel, FieldDescription } from "../field";
const meta = {
  title: "Primitives/SegmentedControl",
  component: SegmentedControl,
  tags: ["autodocs"],
  args: { defaultValue: "monthly" },
} satisfies Meta<typeof SegmentedControl>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Intervals: Story = {
  render: (args) => (
    <Field>
      <FieldLabel>Digest interval</FieldLabel>
      <SegmentedControl {...args}>
        <SegmentedControlItem value="monthly">Monthly</SegmentedControlItem>
        <SegmentedControlItem value="quarterly">Quarterly</SegmentedControlItem>
        <SegmentedControlItem value="yearly">Yearly</SegmentedControlItem>
      </SegmentedControl>
    </Field>
  ),
};
export const TwoOptions: Story = {
  render: (args) => (
    <Field>
      <FieldLabel>Digest interval</FieldLabel>
      <SegmentedControl {...args}>
        <SegmentedControlItem value="monthly">Monthly</SegmentedControlItem>
        <SegmentedControlItem value="yearly">Yearly</SegmentedControlItem>
      </SegmentedControl>
    </Field>
  ),
};
export const PageAction: Story = {
  ...Intervals,
  args: { size: "page-action" },
};
export const PageActionOnPhone: Story = {
  ...PageAction,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Touch: Story = { ...Intervals, args: { size: "touch" } };
export const Disabled: Story = { ...Intervals, args: { disabled: true } };
export const LongContent: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <Field>
      <FieldLabel>Digest interval for Rowanfield</FieldLabel>
      <SegmentedControl {...args}>
        <SegmentedControlItem value="monthly">
          Monthly digest
        </SegmentedControlItem>
        <SegmentedControlItem value="quarterly">
          Quarterly digest
        </SegmentedControlItem>
        <SegmentedControlItem value="yearly">
          Yearly digest
        </SegmentedControlItem>
      </SegmentedControl>
      <FieldDescription>
        Choose how often Rowanfield's digest arrives.
      </FieldDescription>
    </Field>
  ),
};

export const StorageGrouping: Story = {
  args: { defaultValue: "person", variant: "grouping" },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <SegmentedControl {...args} aria-label="Group storage">
      <SegmentedControlItem value="person">By person</SegmentedControlItem>
      <SegmentedControlItem value="agent">By agent</SegmentedControlItem>
    </SegmentedControl>
  ),
};

export const StorageGroupingLong: Story = {
  ...StorageGrouping,
  render: (args) => (
    <div style={{ fontSize: "200%" }}>
      <SegmentedControl {...args} aria-label="Group storage">
        <SegmentedControlItem value="person">
          По имени участника
        </SegmentedControlItem>
        <SegmentedControlItem value="agent">
          По имени агента
        </SegmentedControlItem>
      </SegmentedControl>
    </div>
  ),
};

export const ReadingPreferences: Story = {
  args: { defaultValue: "system", variant: "preferences", size: "touch" },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <SegmentedControl {...args} aria-label="Motion">
      <SegmentedControlItem value="system">
        Match my device
      </SegmentedControlItem>
      <SegmentedControlItem value="less">Less motion</SegmentedControlItem>
    </SegmentedControl>
  ),
};

export const ReadingPreferencesLong: Story = {
  ...ReadingPreferences,
  render: (args) => (
    <SegmentedControl {...args} aria-label="Настройки движения">
      <SegmentedControlItem value="system">
        Как в настройках устройства
      </SegmentedControlItem>
      <SegmentedControlItem value="less">
        Уменьшить движение
      </SegmentedControlItem>
    </SegmentedControl>
  ),
};
