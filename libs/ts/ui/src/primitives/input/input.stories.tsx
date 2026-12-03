import type { Meta, StoryObj } from "@storybook/react-vite";
import { Input } from "./input";
import { Field, FieldLabel, FieldError } from "../field";
const meta = {
  title: "Primitives/Input",
  component: Input,
  tags: ["autodocs"],
  args: { defaultValue: "Crew release checklist" },
  render: (args) => (
    <Field>
      <FieldLabel>Page title</FieldLabel>
      <Input {...args} />
    </Field>
  ),
} satisfies Meta<typeof Input>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};
export const Placeholder: Story = {
  args: { defaultValue: "", placeholder: "Crew setup for dispatchers" },
};
export const Invalid: Story = {
  render: (args) => (
    <Field invalid>
      <FieldLabel>Page title</FieldLabel>
      <Input {...args} />
      <FieldError match>Choose a unique title for this page.</FieldError>
    </Field>
  ),
};
export const Disabled: Story = { args: { disabled: true } };
export const ReadOnly: Story = { args: { readOnly: true } };
export const Small: Story = { args: { size: "sm" } };
export const LongContent: Story = {
  args: { defaultValue: "Incident review: dispatch outage at Rowanfield" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
