import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronDown,
  ChevronRight,
  Flag,
  House,
  Inbox,
  Layers,
  Newspaper,
  Search,
  UserRound,
  Wrench,
} from "lucide-react";
import { useState } from "react";
import { Icon } from "../../../icon";
import { Badge } from "../../../primitives/badge";
import { Card } from "../../../primitives/card";
import { Tag } from "../../../primitives/tag";
import { Tile } from "../../../primitives/tile";
import { Tray } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { GoalStatus } from "../../goals/goal-status";
import { RequestRow } from "../../requests/request-row";
import { agent, goalChecks, space, world } from "../../story-data/world";
import { TaskStrip, TaskStripList } from "../../tasks/task-strip";
import { ReadOnlyHold, type ReadOnlyHoldProps } from "./read-only-hold";
import styles from "./read-only-hold-stories.module.css";

function fixture<T>(value: T | undefined): T {
  if (!value) {
    throw new Error("The hold stories need the shared space and work records.");
  }
  return value;
}

const request = fixture(world.requests.find(({ id }) => id === "r1"));
const goal = fixture(world.goals.find(({ key }) => key === "G-2"));
const canceled = fixture(world.tasks.find(({ key }) => key === "T-41"));
const ops = fixture(space("ops"));
const launch = fixture(
  world.archivedSpaces.find(({ id }) => id === "fall-webinars"),
);
const asker = fixture(agent(request.agent));
const worker = fixture(agent(canceled.agent));
const goalOwner = goal.owner.split(" ", 1)[0] ?? goal.owner;

type LineProps = Extract<ReadOnlyHoldProps, { variant?: "line" }>;

const phoneNavigation = [
  { label: "Home", icon: House },
  { label: "Inbox", icon: Inbox },
  { label: "Feed", icon: Newspaper },
  { label: "Spaces", icon: Layers },
  { label: "Me", icon: UserRound },
];

function HeldRows({
  reason,
  lift,
  organization,
}: LineProps & { organization: string }) {
  return (
    <div className={styles.rowsStage} data-hold-story="rows">
      <div className={styles.phoneHeader} aria-hidden="true">
        <div className={styles.phoneTitle}>
          <Tile icon={Wrench} tone="tint-1" />
          <div>
            <strong>
              {ops.name} <Icon icon={ChevronDown} size="sm" />
            </strong>
            <br />
            {organization}
          </div>
          <Icon icon={Search} size="md" className={styles.search} />
        </div>
        <div className={styles.phoneSections}>
          {["Overview", "Goals", "Tasks", "Knowledge", "Files"].map(
            (section) => (
              <span key={section}>{section}</span>
            ),
          )}
        </div>
      </div>
      <Tray className={styles.rowsTray}>
        <Card className={styles.rows} size="tight" data-hold-story="rows-card">
          <RequestRow
            className={styles.request}
            request={{
              kind: request.kind,
              question: request.q,
              space: ops.name,
              figure: request.fig,
              age: request.age,
              asker: {
                name: asker.name,
                tone: "tint-2",
                harness: asker.harness,
              },
            }}
            actions={<ReadOnlyHold reason={reason} lift={lift} />}
          />
          <div className={styles.canceled}>
            <TaskStripList>
              <TaskStrip
                task={{
                  taskKey: canceled.key,
                  title: canceled.title,
                  state: "canceled",
                }}
              />
            </TaskStripList>
            <p className={styles.provenance}>
              <Tile letter={worker.name.charAt(0)} size="sm" tone="tint-3" />
              <strong>{worker.name}</strong> · Canceled · read-only
            </p>
          </div>
          <GoalStatus
            className={styles.goal}
            goal={{
              name: goal.name,
              due: `${goal.due} · ${goalOwner} owns it · read-only`,
              state: goal.state,
              checks: goalChecks(goal),
            }}
          />
        </Card>
      </Tray>
      <div className={styles.phoneNav} aria-hidden="true">
        {phoneNavigation.map(({ label, icon }) => (
          <span key={label} data-current={label === "Spaces" || undefined}>
            <span className={styles.navIcon}>
              <Icon icon={icon} size="md" />
              {label === "Inbox" && <Badge count={3} placement="phone" />}
            </span>
            {label}
          </span>
        ))}
      </div>
    </div>
  );
}

function ArchivedSpace({
  empty,
  onUnarchive,
}: {
  empty?: boolean;
  onUnarchive?: () => void;
}) {
  return (
    <section
      className={styles.archive}
      aria-label={launch.name}
      data-hold-story="archive"
    >
      <ReadOnlyHold
        variant="archive"
        space={launch.name}
        archivedOn={launch.archived}
        onUnarchive={onUnarchive}
      >
        <div className={styles.archiveBody}>
          <div className={styles.archiveContext}>
            <nav className={styles.breadcrumb} aria-label="Breadcrumb">
              <span>Spaces</span>
              <Icon icon={ChevronRight} size="sm" />
              <span aria-current="page">{launch.name}</span>
            </nav>
            <span>{onUnarchive ? "Owner" : "Viewer · read-only"}</span>
          </div>
          <div className={styles.heading}>
            <Tile icon={Flag} tone="tint-1" />
            <h1>{launch.name}</h1>
            <Tag>Read-only</Tag>
          </div>
          {!empty && (
            <TaskStripList>
              {launch.tasks.map((task) => (
                <TaskStrip
                  key={task.key}
                  task={{
                    taskKey: task.key,
                    title: task.title,
                    state: "done",
                    age: launch.archived,
                  }}
                />
              ))}
            </TaskStripList>
          )}
        </div>
      </ReadOnlyHold>
    </section>
  );
}

function LineExample({
  withoutLift,
  long,
}: {
  withoutLift?: boolean;
  long?: boolean;
}) {
  const [message, setMessage] = useState("");
  const organization = long ? world.worstCase.org.name : world.org.name;
  const area = long ? `${ops.name} in ${organization}` : ops.name;
  return (
    <main className={styles.example}>
      <HeldRows
        reason={`${area} is read-only while its storage is over the limit.`}
        lift={
          withoutLift
            ? undefined
            : {
                label: "Trim older versions",
                onLift: () => {
                  setMessage("Opens Trim older versions");
                },
              }
        }
        organization={organization}
      />
      <VisuallyHidden role="status">{message}</VisuallyHidden>
    </main>
  );
}

function ArchiveExample({
  canUnarchive,
  empty,
}: {
  canUnarchive?: boolean;
  empty?: boolean;
}) {
  const [message, setMessage] = useState("");
  return (
    <main className={styles.example}>
      <ArchivedSpace
        empty={empty}
        onUnarchive={
          canUnarchive
            ? () => {
                setMessage(`Opens Unarchive ${launch.name}`);
              }
            : undefined
        }
      />
      <VisuallyHidden role="status">{message}</VisuallyHidden>
    </main>
  );
}

const meta = {
  title: "Product/Shared/ReadOnlyHold",
  component: ReadOnlyHold,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof ReadOnlyHold>;

export default meta;
type Story = StoryObj;

export const Line: Story = { render: () => <LineExample /> };
export const LineWithoutLift: Story = {
  render: () => <LineExample withoutLift />,
};
export const Archived: Story = {
  render: () => <ArchiveExample canUnarchive />,
};
export const ArchivedReader: Story = { render: () => <ArchiveExample /> };
export const BlankArchive: Story = {
  render: () => <ArchiveExample empty />,
};
export const LongNamesOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <LineExample long />,
};
