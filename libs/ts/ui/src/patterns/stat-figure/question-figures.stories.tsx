import type { Meta, StoryObj } from "@storybook/react-vite";
import { useLayoutEffect } from "react";
import { AmountFigure, ChangedValue, LargeNumber } from "./question-figures";

const meta = {
  title: "Patterns/QuestionFigures",
  tags: ["rtl"],
} satisfies Meta;

export default meta;
type Story = StoryObj;

function FigureSamples() {
  return (
    <>
      <LargeNumber value="0" noun="checks passed" />
      <LargeNumber value="1,251" noun="reviews" />
      <ChangedValue
        from="Dec 10"
        to="Dec 12"
        fromState="At risk"
        toState="7 days to go"
      />
      <AmountFigure value="$1,240,000.00" purpose="Printing" />
      <AmountFigure value="$12,400,000.00" purpose="The full order" />
      <AmountFigure value="$0.00" />
    </>
  );
}

function EnlargedFigures() {
  useLayoutEffect(() => {
    const root = document.documentElement;
    const previous = root.style.fontSize;
    root.style.fontSize = "200%";
    return () => {
      root.style.fontSize = previous;
    };
  }, []);

  return <FigureSamples />;
}

export const Figures: Story = { render: () => <FigureSamples /> };
export const FiguresPhone: Story = {
  ...Figures,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const EnlargedPhone: Story = {
  globals: FiguresPhone.globals,
  render: () => <EnlargedFigures />,
};
