import type { Meta, StoryObj } from "@storybook/react-vite";
import { Checkbox, CheckboxIndicator } from "./checkbox";
import { Field, FieldLabel, FieldDescription } from "../field";
const meta = {
  title: "Primitives/Checkbox",
  component: Checkbox,
  tags: ["autodocs"],
} satisfies Meta<typeof Checkbox>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Unchecked: Story = {
  render: ({ disabled, ...args }) => (
    <Field disabled={disabled}>
      <Checkbox {...args}>
        <CheckboxIndicator />
      </Checkbox>
      <FieldLabel>Activity on pages you follow</FieldLabel>
    </Field>
  ),
};
export const Checked: Story = { ...Unchecked, args: { defaultChecked: true } };
export const Indeterminate: Story = {
  ...Unchecked,
  args: { defaultChecked: "indeterminate" },
};
export const Disabled: Story = {
  ...Checked,
  args: { disabled: true, defaultChecked: true },
};
export const DisabledUnchecked: Story = {
  ...Unchecked,
  args: { disabled: true },
};
export const DisabledIndeterminate: Story = {
  ...Indeterminate,
  args: { disabled: true, defaultChecked: "indeterminate" },
};
export const EmailPreference: Story = {
  render: ({ disabled, ...args }) => (
    <Field disabled={disabled}>
      <Checkbox {...args} name="followed-page-activity" defaultChecked>
        <CheckboxIndicator />
      </Checkbox>
      <FieldLabel>Activity on pages you follow</FieldLabel>
      <FieldDescription>
        Email me when someone requests changes or approves a page I follow.
      </FieldDescription>
    </Field>
  ),
};
export const LongContent: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: ({ disabled, ...args }) => (
    <Field disabled={disabled}>
      <Checkbox {...args}>
        <CheckboxIndicator />
      </Checkbox>
      <FieldLabel>
        Activity on Crew setup for dispatchers and every other page you follow
        at Rowanfield
      </FieldLabel>
      <FieldDescription>
        Miles Carter requested changes on Crew release checklist. Email me when
        a page I follow needs attention.
      </FieldDescription>
    </Field>
  ),
};
