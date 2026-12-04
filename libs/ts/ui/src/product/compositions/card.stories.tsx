import type { Meta, StoryObj } from "@storybook/react-vite";
import { Search, Wrench } from "lucide-react";
import { StatFigure } from "../../patterns/stat-figure";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Badge } from "../../primitives/badge";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Field, FieldLabel } from "../../primitives/field";
import { IconButton } from "../../primitives/icon-button";
import { Input } from "../../primitives/input";
import { Kbd } from "../../primitives/kbd";
import { Tag } from "../../primitives/tag";
import { Tile } from "../../primitives/tile";
import { HarnessLogo } from "../agents/harness-logo";
import { CheckPipsLegend } from "../goals/check-pips";
import { GoalStatus } from "../goals/goal-status";
import { AgentMark } from "../shared/agent-mark";
import { StatusLabel } from "../shared/status-label";
import { agent, goalChecks, person, space, world } from "../story-data/world";
import styles from "./card-stories.module.css";

const meta = {
  title: "Product/Compositions/Card",
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const identities = [agent("Scout"), agent("Harbor"), agent("Quill")];
const dana = person("Dana Brooks");

function GoalExample() {
  const goal = world.goals.find(({ name }) => name === "Crew launch");
  if (!goal) throw new Error("The goal card requires a sample goal.");
  return (
    <GoalStatus
      goal={{
        ...goal,
        space: space(goal.space)?.name,
        checks: goalChecks(goal),
      }}
    />
  );
}

export const Primitives: Story = {
  render: () => (
    <Card className={styles.sheet} render={<section />} aria-label="Primitives">
      <div className={styles.row}>
        <Button variant="primary">Approve</Button>
        <Button>Decline</Button>
        <Button variant="ghost">Skip</Button>
        <Button variant="danger">Delete</Button>
        <IconButton icon={Search} label="Search" />
      </div>
      <div className={styles.row}>
        <StatusLabel object="goal" state="on" />
        <StatusLabel object="goal" state="risk" />
        <StatusLabel object="goal" state="off" />
        <StatusLabel object="task" state="planned" />
        <Tag>Admin</Tag>
        <Badge count={3} />
        <HarnessLogo harness="codex" presentation="named" />
        <Kbd label="Command K">⌘K</Kbd>
      </div>
      <div className={styles.row}>
        <Avatar role="img" aria-label="Elena Ortiz">
          <AvatarFallback aria-hidden="true">{world.me.initial}</AvatarFallback>
        </Avatar>
        <Avatar role="img" aria-label="Dana Brooks" size="sm">
          <AvatarFallback aria-hidden="true">{dana?.initial}</AvatarFallback>
        </Avatar>
        {identities.map(
          (identity) =>
            identity && (
              <AgentMark
                key={identity.id}
                name={identity.name}
                tone={tones[identity.tint]}
                harness={identity.harness}
              />
            ),
        )}
        <Tile
          letter={world.org.initial}
          variant="label"
          tone="inverse"
          label={world.org.name}
        />
        <Tile icon={Wrench} label="Customer research" />
      </div>
      <div className={styles.row}>
        <span className={styles.ring} role="img" aria-label="2 of 3 on track" />
        <StatFigure name="Spend today" value="$38.10" label="today" />
      </div>
      <GoalExample />
      <CheckPipsLegend />
      <Field>
        <FieldLabel>Reason</FieldLabel>
        <Input placeholder="Why you declined" />
      </Field>
    </Card>
  ),
};
