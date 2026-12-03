import type { Meta, StoryObj } from "@storybook/react-vite";
import { useId } from "react";
import { fieldServiceCards } from "../pricing-section/pricing-section.stories";
import styles from "../reveal/reveal-stories.module.css";
import { Section, SectionHeading } from "../section";
import { Sequence } from "./sequence";

const meta = {
  title: "Marketing/Sequence",
  component: Sequence,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: { children: fieldServiceCards },
} satisfies Meta<typeof Sequence>;

export default meta;
type Story = StoryObj<typeof meta>;

export const RevealsInOrder: Story = {
  render: function Render(args) {
    const titleId = useId();

    return (
      <Section titleId={titleId}>
        <div className={styles.firstScreen}>
          <SectionHeading
            id={titleId}
            title="From the first visit to closeout"
            description="Scroll to see how visits move through each team."
          />
        </div>
        <Sequence
          {...args}
          style={{
            display: "grid",
            gridTemplateColumns:
              "repeat(auto-fit, minmax(min(100%, var(--pricing-section-card-width)), 1fr))",
            gap: "var(--space-md)",
          }}
        />
      </Section>
    );
  },
};

export const ReducedMotion: Story = {
  ...RevealsInOrder,
  globals: { motion: "reduce" },
};
