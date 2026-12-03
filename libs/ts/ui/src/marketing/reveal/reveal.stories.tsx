import type { Meta, StoryObj } from "@storybook/react-vite";
import { PageHeader } from "../../patterns/page-header";
import { frameExamples } from "../product-frame/product-frame.stories";
import styles from "./reveal-stories.module.css";
import { Reveal } from "./reveal";

export const plansHeader = (
  <PageHeader
    className={styles.firstScreen}
    title="Plans"
    description="Compare Starter, Crew and Fleet."
  />
);

const meta = {
  title: "Marketing/Reveal",
  component: Reveal,
  tags: ["autodocs"],
  excludeStories: ["plansHeader"],
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <div className={styles.frameStory}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof Reveal>;

export default meta;
type Story = StoryObj;

export const InViewOnLoad: Story = {
  render: () => <Reveal>{frameExamples.members}</Reveal>,
};

export const ScrollIntoView: Story = {
  render: () => (
    <>
      {plansHeader}
      <Reveal>{frameExamples.plans}</Reveal>
    </>
  ),
};

export const ReducedMotion: Story = {
  ...ScrollIntoView,
  globals: { motion: "reduce" },
};

export const OnPhone: Story = {
  ...ScrollIntoView,
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};
