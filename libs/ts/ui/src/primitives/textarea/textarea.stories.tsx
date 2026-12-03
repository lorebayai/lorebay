import type { Meta, StoryObj } from "@storybook/react-vite";
import type { ReactNode } from "react";
import {
  AnswerExample,
  ReasonExample,
  ReasonSamples,
} from "./textarea.examples";
import { Textarea } from "./textarea";
import styles from "./textarea-stories.module.css";

const meta = {
  title: "Primitives/Textarea",
  component: Textarea,
  tags: ["autodocs"],
  parameters: { controls: { disable: true } },
} satisfies Meta<typeof Textarea>;
export default meta;
type Story = StoryObj;

const reason =
  "The amount doesn’t match the purchase order. Please ask for a corrected invoice before resubmitting it. Send the corrected invoice to Dana for approval as soon as the amounts match.";
const longReason =
  "Please see https://rowanfield.example/ops/vendors/tidewater-print-and-packaging/invoices/2026-10/INV-004821-corrected.pdf for the corrected invoice. The October order was for 3,000 boxes and included separate freight.";

function stage(children: ReactNode, phone = false) {
  return (
    <div
      className={styles.stage}
      data-intrinsic
      data-phone={phone || undefined}
    >
      {children}
    </div>
  );
}

export const Reason: Story = { render: () => stage(<ReasonExample />) };
export const Writing: Story = {
  render: () =>
    stage(
      <ReasonExample initialValue="Please check the amount against the purchase order." />,
    ),
};
export const NearLimit: Story = {
  render: () => stage(<ReasonExample initialValue={reason} />),
};
export const OverLimit: Story = {
  render: () => stage(<ReasonExample initialValue={longReason} />),
};
export const ReasonSent: Story = {
  render: () => stage(<ReasonExample initialSent initialValue={reason} />),
};
export const DisabledAndReadOnly: Story = {
  render: () => stage(<ReasonSamples />),
};
export const OnPhone: Story = {
  render: () => stage(<ReasonExample phone />, true),
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Answer: Story = { render: () => stage(<AnswerExample />) };
export const AnswerSent: Story = {
  render: () =>
    stage(
      <AnswerExample initialAnswer="Refund $320 now, and the rest once the box is back." />,
    ),
};
export const WorstCase: Story = {
  render: () =>
    stage(
      <ReasonExample initialValue={`${longReason}\nRéférence • 請求書 • 📦`} />,
    ),
};

export const LargeText: Story = {
  render: () =>
    stage(
      <label>
        Suggest a change
        <Textarea size="lg" defaultValue="Link the launch checklist." />
      </label>,
    ),
};

export const DocumentTitle: Story = {
  render: () =>
    stage(
      <label>
        Title
        <Textarea
          variant="document-title"
          rows={1}
          maxRows={6}
          required
          defaultValue="Crew plan limits"
        />
      </label>,
    ),
};

export const DocumentSummary: Story = {
  render: () =>
    stage(
      <label>
        Summary
        <Textarea
          variant="document-summary"
          rows={1}
          maxRows={5}
          required
          maxLength={120}
          defaultValue="User limits and phone support for Crew and Fleet."
        />
      </label>,
    ),
};
