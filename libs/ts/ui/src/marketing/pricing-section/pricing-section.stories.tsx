import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { Card, CardTitle } from "../../primitives/card";
import { Checkbox, CheckboxIndicator } from "../../primitives/checkbox";
import { Field, FieldLabel } from "../../primitives/field";
import { PricingSection } from "./pricing-section";

export const fieldServiceCards = [
  ["Field crews", "Schedule every visit from one board."],
  ["Dispatch", "Route the nearest crew in one step."],
  ["Back office", "Reconcile each job when it closes."],
].map(([title, description]) => (
  <Card key={title}>
    <CardTitle level={3}>{title}</CardTitle>
    <p>{description}</p>
  </Card>
));

const meta = {
  title: "Marketing/PricingSection",
  component: PricingSection,
  tags: ["autodocs"],
  excludeStories: ["fieldServiceCards"],
  parameters: { layout: "fullscreen" },
  args: {
    title: "One board for every visit",
    description: "See how Rowanfield keeps each team in sync.",
    cards: fieldServiceCards,
  },
} satisfies Meta<typeof PricingSection>;

export default meta;
type Story = StoryObj<typeof meta>;

export const ThreeCards: Story = {};

export const TwoCards: Story = {
  args: { cards: fieldServiceCards.slice(0, 2) },
};

export const OneCard: Story = { args: { cards: fieldServiceCards[0] } };

export const WithControlsAndFootnote: Story = {
  args: { footnote: "The visit history stays on the board after closeout." },
  render: function Render(args) {
    const [dispatchOnly, setDispatchOnly] = useState(false);

    return (
      <PricingSection
        {...args}
        controls={
          <Field>
            <Checkbox
              checked={dispatchOnly}
              onCheckedChange={(checked) => {
                setDispatchOnly(checked === true);
              }}
            >
              <CheckboxIndicator />
            </Checkbox>
            <FieldLabel>Show dispatch only</FieldLabel>
          </Field>
        }
        cards={dispatchOnly ? fieldServiceCards[1] : args.cards}
      />
    );
  },
};

export const LongCopyOnPhone: Story = {
  args: {
    title:
      "Keep field crews and the back office in sync from the first scheduled visit to the last job of the day",
    description:
      "When a visit changes, dispatch can find a crew and update the board so the people doing the work and the people closing it out can both see what happened.",
    footnote:
      "The visit history stays on the board so teams can look up the original schedule and any changes after the job closes.",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
