import type { Meta, StoryObj } from "@storybook/react-vite";
import { Bot, FileCheck2, Target, Users } from "lucide-react";
import { fn } from "storybook/test";
import { people } from "../../story-data";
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
        icon={Target}
        label="My goals"
        fact="1 off track"
        factTone="danger"
        onClick={args.onClick}
      />
      <CardSummaryRow
        icon={Bot}
        label="At work now"
        fact="2 failed"
        factTone="danger"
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
        factTone="default"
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
        icon={Bot}
        label="At work now"
        fact="2 working"
        factTone="muted"
        onClick={args.onClick}
      />
      <CardSummaryRow
        icon={FileCheck2}
        label="Latest results"
        onClick={args.onClick}
      />
      <CardSummaryRow
        icon={Target}
        label={`Goals assigned to ${people.long.name}`}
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
    </CardSummaryList>
  ),
};
