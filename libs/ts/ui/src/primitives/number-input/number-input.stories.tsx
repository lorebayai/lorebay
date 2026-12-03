import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  NumberInput,
  NumberInputGroup,
  NumberInputControl,
  NumberInputDecrement,
  NumberInputIncrement,
} from "./number-input";
import { Field, FieldLabel, FieldDescription } from "../field";
const meta = {
  title: "Primitives/NumberInput",
  component: NumberInput,
  tags: ["autodocs"],
  args: { defaultValue: 5, min: 0 },
} satisfies Meta<typeof NumberInput>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  render: (args) => (
    <Field>
      <FieldLabel>Agents per person</FieldLabel>
      <NumberInput {...args}>
        <NumberInputGroup>
          <NumberInputDecrement aria-label="Decrease agents per person" />
          <NumberInputControl />
          <NumberInputIncrement aria-label="Increase agents per person" />
        </NumberInputGroup>
      </NumberInput>
    </Field>
  ),
};
export const Money: Story = {
  args: {
    step: 0.01,
    defaultValue: 50,
    locale: "en-US",
    format: { style: "currency", currency: "USD" },
  },
  render: (args) => (
    <Field>
      <FieldLabel>Goal budget in USD</FieldLabel>
      <NumberInput {...args}>
        <NumberInputGroup>
          <NumberInputDecrement aria-label="Decrease goal budget" />
          <NumberInputControl />
          <NumberInputIncrement aria-label="Increase goal budget" />
        </NumberInputGroup>
      </NumberInput>
      <FieldDescription>
        Agents working on Onboarding for new teammates keep their spend under
        this budget.
      </FieldDescription>
    </Field>
  ),
};
export const Disabled: Story = { ...Default, args: { disabled: true } };
export const LongContent: Story = {
  ...Money,
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <Field>
      <FieldLabel>Goal budget in USD</FieldLabel>
      <NumberInput {...args}>
        <NumberInputGroup>
          <NumberInputDecrement aria-label="Decrease goal budget" />
          <NumberInputControl />
          <NumberInputIncrement aria-label="Increase goal budget" />
        </NumberInputGroup>
      </NumberInput>
      <FieldDescription>
        Agents working on Onboarding for new teammates keep their spend under
        this budget.
      </FieldDescription>
    </Field>
  ),
};
