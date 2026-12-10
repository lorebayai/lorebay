import type { Meta, StoryObj } from "@storybook/react-vite";
import { useId, type ReactNode } from "react";
import { fn } from "storybook/test";
import { Button } from "../../primitives/button";
import { Card, CardTitle } from "../../primitives/card";
import { DialogFooter } from "../../primitives/dialog";
import { Field, FieldLabel } from "../../primitives/field";
import { Input } from "../../primitives/input";
import { OutcomeLine } from "./outcome-line";

function RenameReportForm({
  children,
  loading,
}: {
  children: ReactNode;
  loading?: boolean;
}) {
  const titleId = useId();
  return (
    <Card
      render={
        <form
          aria-labelledby={titleId}
          onSubmit={(event) => {
            event.preventDefault();
          }}
        />
      }
    >
      <CardTitle id={titleId}>Rename the report</CardTitle>
      <Field>
        <FieldLabel>Report name</FieldLabel>
        <Input name="name" defaultValue="Quarterly report" />
      </Field>
      {children}
      <DialogFooter>
        <Button type="reset" variant="secondary" size="page-action">
          Cancel
        </Button>
        <Button
          type="submit"
          variant="primary"
          size="page-action"
          loading={loading}
        >
          Save
        </Button>
      </DialogFooter>
    </Card>
  );
}

const meta = {
  title: "Patterns/OutcomeLine",
  component: OutcomeLine,
  tags: ["autodocs"],
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "var(--space-reading-max)" }}>
        <Story />
      </div>
    ),
  ],
  render: (args) => (
    <RenameReportForm>
      <OutcomeLine {...args} />
    </RenameReportForm>
  ),
} satisfies Meta<typeof OutcomeLine>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Refused: Story = {
  args: {
    outcome: {
      kind: "refused",
      message: "A report with that name already exists.",
    },
  },
};

export const RefusedWithoutSentence: Story = {
  args: { outcome: { kind: "refused" } },
};

export const Unknown: Story = {
  args: { outcome: { kind: "unknown" } },
};

export const PendingReported: Story = {
  args: {
    outcome: {
      kind: "pending",
      message: "Your change is waiting for approval.",
    },
  },
};

export const InFlight: Story = {
  args: { outcome: { kind: "pending" } },
  render: (args) => (
    <RenameReportForm loading>
      <OutcomeLine {...args} />
    </RenameReportForm>
  ),
};

export const FailedRead: Story = {
  args: {
    outcome: { kind: "failed", message: "Couldn't load the preview." },
    onRetry: fn(),
  },
};

export const LongSentencePhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: {
    outcome: {
      kind: "refused",
      message:
        "A report with this name already exists in this folder, and each report needs a unique title so readers can tell them apart when searching or exporting files. Choose another name, then save the report to keep your draft changes.",
    },
  },
};

export const AllDark: Story = {
  globals: { theme: "dark" },
  render: () => (
    <RenameReportForm>
      <OutcomeLine {...Refused.args} />
      <OutcomeLine {...Unknown.args} />
      <OutcomeLine {...PendingReported.args} />
      <OutcomeLine {...FailedRead.args} />
    </RenameReportForm>
  ),
};

export const RightToLeft: Story = {
  args: Refused.args,
  render: (args) => (
    <div dir="rtl">
      <RenameReportForm>
        <OutcomeLine {...args} />
      </RenameReportForm>
    </div>
  ),
};
