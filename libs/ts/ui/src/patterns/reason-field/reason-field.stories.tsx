import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { Card } from "../../primitives/card";
import { ReasonField, resolveReasonField, type ReasonFieldProps } from ".";
import styles from "./reason-field.stories.module.css";

const optional = {
  label: "Why decline?",
  options: [
    { id: "amount", label: "Wrong amount", value: "wrong amount" },
    { id: "payee", label: "Not ours to pay", value: "not ours to pay" },
    { id: "later", label: "Pay later", value: "pay later" },
    { id: "other", label: "Other" },
  ],
  placeholder: "Tell Scout why, in your words",
  hint: "Scout gets your reason as you wrote it.",
} satisfies Partial<ReasonFieldProps>;

const required = {
  variant: "required",
  label: "Reason (shown in its tombstone)",
  options: [
    { id: "draft", label: "Old draft", value: "old drafts" },
    { id: "content", label: "Wrong content", value: "wrong content" },
    {
      id: "privacy",
      label: "Private information",
      value: "private information",
    },
  ],
  placeholder: "Add your own words",
} satisfies Partial<ReasonFieldProps>;

function Example({ value: initial, ...props }: ReasonFieldProps) {
  const [state, setState] = useState(() => ({
    value: initial,
    resolution: resolveReasonField(initial, props.options),
  }));
  const { filled } = state.resolution;
  const isRequired = props.variant === "required";

  return (
    <div
      className={styles.example}
      data-phone={props.size === "phone" || undefined}
    >
      <p className={styles.caption}>
        {isRequired
          ? "Erase v2 of Refund policy for good?"
          : "Decline: Pay Tidewater Print for October?"}
      </p>
      <Card className={styles.frame} data-example-frame>
        <ReasonField
          {...props}
          value={state.value}
          onValueChange={(value, resolution) => {
            setState({ value, resolution });
            props.onValueChange(value, resolution);
          }}
        />
      </Card>
      {isRequired ? (
        <p className={styles.readout}>
          Its dialog's button reads:{" "}
          <strong role="status">
            {filled ? "Erase v2 for good" : "Choose or write a reason"}
          </strong>
        </p>
      ) : null}
    </div>
  );
}

const meta = {
  title: "Patterns/ReasonField",
  component: ReasonField,
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <div className={styles.stage}>
        <Story />
      </div>
    ),
  ],
  args: {
    ...optional,
    value: { selectedId: null, text: "" },
    onValueChange: () => {},
  },
  render: (args) => (
    <Example
      {...args}
      key={`${args.value.selectedId ?? ""}:${args.value.text}`}
    />
  ),
} satisfies Meta<typeof ReasonField>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Optional: Story = {};
export const OptionalChipChosen: Story = {
  args: { value: { selectedId: "amount", text: "" } },
};
export const OptionalWritten: Story = {
  args: { value: { selectedId: null, text: "Superseded by v3" } },
};

export const Required: Story = { args: { ...required, hint: undefined } };
export const RequiredChipChosen: Story = {
  args: {
    ...required,
    hint: undefined,
    value: { selectedId: "draft", text: "" },
  },
};
export const RequiredWritten: Story = {
  args: {
    ...required,
    hint: undefined,
    value: { selectedId: null, text: "Superseded by v3" },
  },
};

const phone = { viewport: { value: "phone", isRotated: false } };
export const OptionalOnPhone: Story = {
  globals: phone,
  args: { size: "phone" },
};
export const RequiredOnPhone: Story = {
  globals: phone,
  args: { ...required, hint: undefined, size: "phone" },
};

export const Disabled: Story = {
  args: { disabled: true, value: { selectedId: "amount", text: "" } },
};

export const LongContentOnPhone: Story = {
  globals: phone,
  args: {
    size: "phone",
    options: [
      {
        id: "reference",
        label: "Nordhafen-Veranstaltungstechnik GmbH",
        value: "wrong supplier",
      },
      { id: "other", label: "Other" },
    ],
    value: {
      selectedId: "reference",
      text: "Déjà réglé par Müller GmbH. Rechnungseingangsbestätigungsnummer: OCT2025TIDEWATERPRINT00000000000000017034.",
    },
  },
};
