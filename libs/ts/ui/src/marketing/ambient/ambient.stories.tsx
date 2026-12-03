import type { Meta, StoryObj } from "@storybook/react-vite";
import { PageHeader } from "../../patterns/page-header";
import styles from "./ambient-stories.module.css";
import { Ambient } from "./ambient";

export function TideLoop() {
  return (
    <svg
      aria-hidden="true"
      className={styles.tide}
      width="400"
      height="160"
      viewBox="0 0 400 160"
    >
      <path
        className={styles.water}
        d="M0 94Q25 84 50 94T100 94T150 94T200 94T250 94T300 94T350 94T400 94V160H0Z"
      />
      <path
        className={styles.waves}
        d="M-50 94Q-25 84 0 94T50 94T100 94T150 94T200 94T250 94T300 94T350 94T400 94T450 94V108Q425 118 400 108T350 108T300 108T250 108T200 108T150 108T100 108T50 108T0 108T-50 108Z"
      />
      <path
        className={styles.buoy}
        d="M172 64A8 8 0 0 1 188 64V78L200 91Q201 97 194 97H166Q159 97 160 91L172 78Z"
      />
    </svg>
  );
}

const meta = {
  title: "Marketing/Ambient",
  component: Ambient,
  tags: ["autodocs"],
  excludeStories: ["TideLoop"],
  args: {
    children: <TideLoop />,
    pauseLabel: "Pause animation",
    playLabel: "Play animation",
  },
} satisfies Meta<typeof Ambient>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const Paused: Story = { args: { defaultPaused: true } };

export const ReducedMotion: Story = { globals: { motion: "reduce" } };

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};

export const OffScreen: Story = {
  parameters: { layout: "fullscreen" },
  render: (args) => (
    <div className={styles.offScreenStory}>
      <PageHeader
        className={styles.firstScreen}
        title="Plans"
        description="Compare Starter, Crew and Fleet."
      />
      <Ambient {...args} />
    </div>
  ),
};
