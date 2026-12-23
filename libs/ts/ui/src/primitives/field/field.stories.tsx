import type { Meta, StoryObj } from "@storybook/react-vite";
import { Field, FieldLabel, FieldDescription, FieldError } from "./field";
import { Input } from "../input";
const meta = {
  title: "Primitives/Field",
  component: Field,
  tags: ["autodocs"],
} satisfies Meta<typeof Field>;
export default meta;
type Story = StoryObj<typeof meta>;

export const WithDescription: Story = {
  render: (args) => (
    <Field {...args}>
      <FieldLabel>Email address</FieldLabel>
      <Input type="email" autoComplete="email" />
      <FieldDescription>Use your Rowanfield email address.</FieldDescription>
    </Field>
  ),
};
export const Invalid: Story = {
  tags: ["rtl"],
  args: { invalid: true },
  render: (args) => (
    <Field {...args}>
      <FieldLabel>Email address</FieldLabel>
      <Input type="email" defaultValue="elena" />
      <FieldError match>
        Enter an email address like elena@rowanfield.example.
      </FieldError>
    </Field>
  ),
};
export const Required: Story = {
  render: (args) => (
    <Field {...args}>
      <FieldLabel>Page title</FieldLabel>
      <Input required defaultValue="Crew release checklist" />
      <FieldDescription>Required to save your page.</FieldDescription>
      <FieldError />
    </Field>
  ),
};
export const Disabled: Story = {
  args: { disabled: true },
  render: (args) => (
    <Field {...args}>
      <FieldLabel>Organization</FieldLabel>
      <Input defaultValue="Rowanfield" />
      <FieldDescription>Your organization manages this name.</FieldDescription>
    </Field>
  ),
};
export const LongContent: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <Field {...args}>
      <FieldLabel>
        Page title for Crew setup for dispatchers at Rowanfield
      </FieldLabel>
      <Input defaultValue="Crew setup for dispatchers" />
      <FieldDescription>
        Choose a title that helps Elena Ortiz, Miles Carter and Priya Nair find
        this page.
      </FieldDescription>
    </Field>
  ),
};

export const IdentityEditor: Story = {
  render: () => (
    <Field variant="identity-editor">
      <FieldLabel>Address at lorebay.example.com</FieldLabel>
      <Input defaultValue="northwind" aria-invalid />
      <FieldDescription role="status">
        This address is taken. Try northwind-team.
      </FieldDescription>
    </Field>
  ),
};

export const NumericSetting: Story = {
  render: () => (
    <Field variant="numeric-setting">
      <FieldLabel>Goal budget in US dollars</FieldLabel>
      <Input type="number" defaultValue="20" />
      <FieldDescription>
        Agents on this goal keep their spend under it.
      </FieldDescription>
    </Field>
  ),
};
