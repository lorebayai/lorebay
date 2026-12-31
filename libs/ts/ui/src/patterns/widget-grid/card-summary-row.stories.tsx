import type { Meta, StoryObj } from "@storybook/react-vite";
import { Bot, FileCheck2, Target, Users, XCircle } from "lucide-react";
import { fn } from "storybook/test";
import { CardSummaryList, CardSummaryRow } from "./card-summary-row";

const meta = {
  title: "Patterns/Widgets/CardSummaryRow",
  component: CardSummaryRow,
  args: {
    icon: Target,
    label: "My goals",
    fact: "1 off track",
    factTone: "danger",
    onClick: fn(),
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "padded" },
} satisfies Meta<typeof CardSummaryRow>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  name: "Phone summary list",
  tags: ["rtl"],
  render: (args) => (
    <CardSummaryList aria-label="Cards">
      <CardSummaryRow
        icon={XCircle}
        label="Failed tasks"
        fact="2 failed"
        factTone="danger"
        onClick={args.onClick}
      />
      <CardSummaryRow
        icon={Target}
        label="My goals"
        fact="1 off track"
        factTone="danger"
        onClick={args.onClick}
      />
      <CardSummaryRow
        icon={Bot}
        label="At work now"
        fact="2 working"
        factTone="success"
        onClick={args.onClick}
      />
      <CardSummaryRow
        icon={FileCheck2}
        label="Latest results"
        onClick={args.onClick}
      />
      <CardSummaryRow
        icon={Users}
        label="Waiting on people"
        fact="10"
        factTone="muted"
        href="#waiting"
        onClick={(event) => {
          event.preventDefault();
          args.onClick?.(event);
        }}
      />
    </CardSummaryList>
  ),
};

export const States: Story = {
  name: "States and long label",
  render: (args) => (
    <CardSummaryList aria-label="Cards">
      <CardSummaryRow
        icon={Target}
        label="My goals"
        fact="1 at risk"
        factTone="muted"
        onClick={args.onClick}
      />
      <CardSummaryRow
        icon={Target}
        label="Goals"
        fact="On track"
        factTone="success"
        onClick={args.onClick}
      />
      <CardSummaryRow
        icon={Target}
        label="Goals covering quarterly regional handovers and launch checklists across all teams"
        fact="Off track"
        factTone="danger"
        onClick={args.onClick}
      />
      <CardSummaryRow
        icon={Bot}
        label="At work now"
        fact="Couldn’t load"
        factTone="danger"
        onClick={args.onClick}
      />
      <CardSummaryRow
        icon={FileCheck2}
        label="Latest results"
        fact="Loading"
        factTone="muted"
        disabled
        onClick={args.onClick}
      />
    </CardSummaryList>
  ),
};
