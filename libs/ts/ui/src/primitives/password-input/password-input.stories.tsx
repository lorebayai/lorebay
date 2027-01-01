import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  PasswordInput,
  PasswordInputControl,
  PasswordInputToggle,
} from "./password-input";
import { Field, FieldLabel, FieldDescription, FieldError } from "../field";
const meta = {
  title: "Primitives/PasswordInput",
  component: PasswordInput,
  tags: ["autodocs"],
} satisfies Meta<typeof PasswordInput>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  render: (args) => (
    <Field>
      <FieldLabel>Password</FieldLabel>
      <PasswordInput {...args}>
        <PasswordInputControl />
        <PasswordInputToggle />
      </PasswordInput>
      <FieldDescription>Use your Rowanfield account password.</FieldDescription>
    </Field>
  ),
};
export const Visible: Story = {
  ...Default,
  args: { defaultVisible: true, defaultValue: "harbor-example-password" },
};
export const Invalid: Story = {
  render: (args) => (
    <Field invalid>
      <FieldLabel>Password</FieldLabel>
      <PasswordInput {...args}>
        <PasswordInputControl />
        <PasswordInputToggle />
      </PasswordInput>
      <FieldError match>Enter your current password to continue.</FieldError>
    </Field>
  ),
};
export const Disabled: Story = { ...Default, args: { disabled: true } };
export const LongContent: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <Field>
      <FieldLabel>Password for your Rowanfield account</FieldLabel>
      <PasswordInput {...args}>
        <PasswordInputControl />
        <PasswordInputToggle />
      </PasswordInput>
      <FieldDescription>
        Sign in to read Crew setup for dispatchers and Crew release checklist.
      </FieldDescription>
    </Field>
  ),
};

export const AnswerPhone: Story = {
  ...Default,
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  args: { size: "answer" },
};
