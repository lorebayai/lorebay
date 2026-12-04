import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronDown,
  House,
  Inbox,
  Layers,
  ListChecks,
  Newspaper,
  Search,
  UserRound,
  Wrench,
} from "lucide-react";
import { useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { NewItemsPill, type NewItemsRow } from "../../patterns/new-items-pill";
import { Badge } from "../../primitives/badge";
import { Card } from "../../primitives/card";
import { Tile } from "../../primitives/tile";
import { Tray, TrayHeader } from "../../primitives/tray";
import { AgentMark } from "../shared/agent-mark";
import { StatusLabel } from "../shared/status-label";
import {
  researchTasks as tasks,
  researchTaskArrivals as newTasks,
  type ListTask as Task,
} from "../story-data/task-list-examples";
import { agent, person, space, world } from "../story-data/world";
import styles from "../../patterns/new-items-pill/new-items-pill-composition.module.css";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function TaskRow({ task }: { task: Task }) {
  const { key, title, state, age, now } = task;
  const entry = agent(task.agent);
  const details = now.replace(/^(Waiting on Miles: |Quiet for 6 h$)/u, "");
  return (
    <div className={styles.task}>
      <span className={styles.state}>
        {state === "Returned" ? (
          <StatusLabel object="review" state="returned" />
        ) : state === "To review" || state === "Delivered" ? (
          <StatusLabel
            object="review"
            state={state === "To review" ? "to-review" : "delivered"}
          />
        ) : (
          <StatusLabel
            object="task"
            state={state.toLowerCase() as Lowercase<typeof state>}
            who={state === "Waiting" ? person("miles")?.name : undefined}
            viewer={world.me.name}
            since={age}
          />
        )}
      </span>
      <span className={styles.taskMain}>
        <span className={styles.title}>
          <span className={styles.taskKey}>{key}</span>
          {title}
        </span>
        <span className={styles.details}>
          <AgentMark
            name={task.agent}
            tone={entry && tones[entry.tint]}
            nested
          />
          {details && <span aria-hidden="true"> · </span>}
          {details.charAt(0).toUpperCase() + details.slice(1)}
        </span>
      </span>
      <span className={styles.age}>{age}</span>
    </div>
  );
}

function taskRows(source: readonly Task[]): NewItemsRow[] {
  return source.map((task) => ({
    id: task.key,
    content: <TaskRow task={task} />,
  }));
}

const workingAndPlanned = taskRows(
  tasks.filter(({ state }) => state === "Working" || state === "Planned"),
);
const arrivals = taskRows(newTasks);
const sections = ["Overview", "Goals", "Tasks", "Knowledge", "Files", "Feed"];
const tabs = [
  { label: "Home", icon: House },
  { label: "Inbox", icon: Inbox },
  { label: "Feed", icon: Newspaper },
  { label: "Spaces", icon: Layers },
  { label: "Me", icon: UserRound },
];

function PhoneTasks({ children }: { children: ReactNode }) {
  const ops = space("research");
  return (
    <div className={styles.phone}>
      <div className={styles.phoneHeader} aria-hidden="true">
        <Tile icon={Wrench} size="phone" tone={ops && tones[ops.tint]} />
        <div className={styles.phoneName}>
          <strong>
            {ops?.name} <Icon icon={ChevronDown} />
          </strong>
          <span>{world.org.name}</span>
        </div>
        <Icon icon={Search} />
      </div>
      <div className={styles.sections} aria-hidden="true">
        {sections.map((section) => (
          <span key={section} data-current={section === "Tasks"}>
            {section}
          </span>
        ))}
      </div>
      <div className={styles.phoneBody}>
        <h2>Tasks</h2>
        {children}
      </div>
      <div className={styles.tabs} aria-hidden="true">
        {tabs.map(({ label, icon }) => (
          <span key={label} data-current={label === "Spaces"}>
            <Icon icon={icon} size="md" />
            {label}
            {label === "Inbox" && (
              <Badge count={3} size="sm" placement="phone" />
            )}
          </span>
        ))}
      </div>
    </div>
  );
}

function TasksExample() {
  const [arriving, setArriving] = useState(false);

  const list = (phone: boolean) => (
    <NewItemsPill
      label={phone ? "Tasks on phone" : "Tasks"}
      size={phone ? "tall" : "default"}
      rows={workingAndPlanned}
      arrivals={arriving ? arrivals : undefined}
      countLabel={(count) =>
        `${String(count)} new ${count === 1 ? "task" : "tasks"}`
      }
    />
  );

  const [reset, setReset] = useState(0);

  return (
    <main className={styles.stage}>
      <div className={styles.switcher} role="group" aria-label="State">
        <button
          type="button"
          aria-pressed={!arriving}
          onClick={() => {
            if (!arriving) return;
            setReset((value) => value + 1);
            setArriving(false);
          }}
        >
          List
        </button>
        <button
          type="button"
          aria-pressed={arriving}
          onClick={() => {
            setArriving(true);
          }}
        >
          3 arrive
        </button>
      </div>
      <div key={reset} className={styles.examples}>
        <div>
          <p className={styles.caption}>
            Customer research › Tasks, Working and Planned
          </p>
          <Tray>
            <TrayHeader icon={ListChecks} heading={<h2>Tasks</h2>} />
            <Card size="tight" className={styles.card}>
              {list(false)}
            </Card>
          </Tray>
        </div>
        <div>
          <p className={styles.caption}>Phone</p>
          <PhoneTasks>{list(true)}</PhoneTasks>
        </div>
      </div>
    </main>
  );
}

const meta = {
  title: "Product/Compositions/NewItemsPill",
  component: TasksExample,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof TasksExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const HeldArrivals: Story = {};
