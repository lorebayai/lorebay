import type { Meta, StoryObj } from "@storybook/react-vite";
import { Card } from "../../primitives/card";
import {
  DeadlineExample,
  stagePhoneDeadline,
  PhoneDeadline,
  phoneGlobals,
} from "../../primitives/date-picker/date-picker.examples";
import styles from "../../primitives/date-picker/date-picker.stories.module.css";
import { StatusLabel } from "../shared/status-label";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { space, world } from "../story-data/world";

const meta = {
  title: "Product/Compositions/DatePicker",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const [goal] = world.goals;
if (!goal) throw new Error("The date picker requires a sample goal.");
const due = new Date(`${goal.due}, 2026 UTC`).toISOString().slice(0, 10);
const byline = `${space(goal.space)?.name ?? goal.space} · ${goal.owner}`;

export const Deadline: Story = {
  render: () => (
    <DeadlineExample
      title={goal.name}
      defaultValue={due}
      byline={byline}
      status={<StatusLabel object="goal" state={goal.state} />}
    />
  ),
};

export const OnPhone: Story = {
  globals: phoneGlobals,
  play: async ({ canvasElement }) => {
    await stagePhoneDeadline({ canvasElement, initial: due });
  },
  render: () => (
    <div className={styles.phoneProduct}>
      <PhoneStoryShell
        space={goal.space}
        tab="Spaces"
        push={{ back: "Goals", title: "Goals" }}
      >
        <section className={styles.phoneGoal}>
          <h1>{goal.name}</h1>
          <p className={styles.phoneByline}>
            <StatusLabel object="goal" state={goal.state} />
            <span>{byline}</span>
          </p>
          <Card size="tight">
            <PhoneDeadline initial={due} />
          </Card>
        </section>
      </PhoneStoryShell>
    </div>
  ),
};
