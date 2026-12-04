import type { Meta, StoryObj } from "@storybook/react-vite";
import { Bot, Ellipsis, Inbox, Target } from "lucide-react";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import { Tray, TrayHeader } from "../../primitives/tray";
import { AgentRow } from "../agents/agent-row";
import { compactExamples } from "../agents/agent-row/agent-row-story-data";
import { GoalStatus } from "../goals/goal-status";
import { RequestRow } from "../requests/request-row";
import { storyRequest } from "../requests/request-row/request-row.fixtures";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { goalChecks, space, world } from "../story-data/world";
import styles from "./tray-stories.module.css";

const meta = {
  title: "Product/Compositions/Tray",
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const requests = world.requests.slice(0, 3).map(({ id }) => storyRequest(id));

export const WaitingOnYou: Story = {
  render: () => (
    <Tray className={styles.waiting} aria-labelledby="waiting-on-you-heading">
      <TrayHeader
        icon={Inbox}
        heading={<h2 id="waiting-on-you-heading">Waiting on you</h2>}
        actions={<IconButton icon={Ellipsis} label="More" size="sm" />}
      />
      <Card>
        <p className={styles.lead}>
          3 wait on you. <span>Two are approvals.</span>
        </p>
        <div className={styles.requests}>
          {requests.map(({ id, data, options }) => (
            <RequestRow
              key={id}
              request={data}
              actions={
                <div className={styles.actions}>
                  <Button variant="primary">{options[0]}</Button>
                  <Button>{options[1]}</Button>
                </div>
              }
            />
          ))}
        </div>
      </Card>
    </Tray>
  ),
};

export const TightAgents: Story = {
  render: () => (
    <Tray className={styles.agents} aria-labelledby="agents-heading">
      <TrayHeader icon={Bot} heading={<h2 id="agents-heading">Agents</h2>} />
      <Card size="tight">
        <ul className={styles.roster} role="list">
          {compactExamples.map((entry) => (
            <AgentRow key={entry.name} variant="compact" {...entry} />
          ))}
        </ul>
      </Card>
    </Tray>
  ),
};

export const MyGoalsOnAPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <PhoneStoryShell>
      <Tray aria-labelledby="my-goals-heading">
        <TrayHeader
          icon={Target}
          heading={
            <h2 id="my-goals-heading" className={styles.phoneHeading}>
              My goals
            </h2>
          }
        />
        <Card>
          {world.goals.slice(0, 3).map((goal) => (
            <GoalStatus
              key={goal.name}
              goal={{
                name: goal.name,
                state: goal.state,
                due: goal.due,
                space: space(goal.space)?.name,
                checks: goalChecks(goal),
              }}
            />
          ))}
        </Card>
      </Tray>
    </PhoneStoryShell>
  ),
};
