import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../primitives/button";
import { PhoneSheet, PhoneSheetContent } from "./phone-sheet";
import { PhoneSheetExample } from "./phone-sheet.examples";

const meta = {
  title: "Patterns/PhoneSheet",
  component: PhoneSheetExample,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof PhoneSheetExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Anchored: Story = {};
export const Question: Story = { args: { variant: "question" } };
export const TallQuestion: Story = {
  args: { variant: "question", tall: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const OpenFromRow: Story = { args: { defaultOpen: false } };

function RecordQuestion({ compact = false }: { compact?: boolean }) {
  return (
    <PhoneSheet defaultOpen>
      <PhoneSheetContent
        variant="question"
        presentation={compact ? "compact-record" : "record"}
        title="Which date should the launch email go out?"
        context="Chapter 4 · Launch email schedule"
      >
        <Button size="page-action">Friday</Button>
        <Button size="page-action">Monday</Button>
      </PhoneSheetContent>
    </PhoneSheet>
  );
}

export const Record: Story = {
  render: () => <RecordQuestion />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const CompactRecord: Story = {
  render: () => <RecordQuestion compact />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
