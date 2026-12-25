import type { Meta, StoryObj } from "@storybook/react-vite";
import { ListChecks } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Tile } from "../../../primitives/tile";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { cx } from "../../../styles/cx";
import { StatusLabel } from "../../shared/status-label";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { agent, world } from "../../story-data/world";
import type { AnswerPick } from "../answer-options";
import {
  FaceTab,
  FaceTabTask,
  type FaceTabAnswer,
  type FaceTabTaskProps,
} from "./face-tab";
import styles from "./face-tab-stories.module.css";

const meta = {
  title: "Product/Requests/FaceTab",
  component: FaceTab,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof FaceTab>;

export default meta;
type Story = StoryObj;

function fixture<T>(value: T | undefined): T {
  if (value === undefined)
    throw new Error(
      "A face tab needs its request, participant and target context.",
    );
  return value;
}

const refund = fixture(world.requests.find(({ id }) => id === "r2"));
const partner = fixture(world.waitingOnOthers.find(({ id }) => id === "o3"));
const finance = fixture(world.people.find(({ id }) => id === "dana"));
const elena = fixture(world.people.find(({ id }) => id === "elena"));
const options = refund.options
  .slice(0, 2)
  .map((label) => ({ id: label, label }));

function task(key: string) {
  return fixture(world.tasks.find((entry) => entry.key === key));
}

const refunds = task("T-41");
const invoice = task("T-38");
const calls = task("T-48");
const partnerKit = task("T-29");
const answerTime = "10:24 AM";
const answerDateTime = "10:24";

function taskDetails(entry: {
  key: string;
  title: string;
  now: string;
  agent: string;
}) {
  const tint = agent(entry.agent)?.tint;
  return {
    taskKey: entry.key,
    title: entry.title,
    progress: entry.now,
    agent: (
      <Tile
        letter={entry.agent.charAt(0)}
        tone={tint === 3 ? "tint-3" : tint === 2 ? "tint-2" : "tint-1"}
        aria-hidden="true"
      />
    ),
  };
}

const waitingOnMiles: FaceTabTaskProps = {
  ...taskDetails(calls),
  recipient: { state: "waiting", who: partner.who, age: partner.age },
};

const worst: FaceTabTaskProps = {
  ...taskDetails({
    key: refunds.key,
    title:
      "Überweisung an Müller GmbH, Rechnungsprüfung für die Zahlungen im November",
    now: "Waiting on Dana Brooks-Brandstetter for the $1,240,000.00 approval",
    agent: "Reconciliation helper for EMEA",
  }),
  recipient: {
    state: "waiting",
    who: "Dana Brooks-Brandstetter",
    age: "99+ d",
  },
};

function RefundTask({
  answered = false,
  disabled = false,
}: {
  answered?: boolean;
  disabled?: boolean;
}) {
  const [answer, setAnswer] = useState<FaceTabAnswer | undefined>(
    answered
      ? {
          by: world.me.first,
          choice: fixture(options[0]).label,
          time: answerTime,
          dateTime: answerDateTime,
        }
      : undefined,
  );
  function recordAnswer({ option, text }: AnswerPick) {
    setAnswer({
      by: world.me.first,
      choice: text ?? option.label,
      time: answerTime,
      dateTime: answerDateTime,
    });
  }

  return (
    <FaceTabTask
      {...taskDetails(refunds)}
      recipient={{
        state: "waiting",
        who: elena.name,
        forViewer: elena.id === world.me.personal,
        age: refund.age,
      }}
      question={{ prompt: refund.q, options, disabled, onPick: recordAnswer }}
      answer={answer}
    />
  );
}

function Case({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className={styles.case}>
      <p>{label}</p>
      {children}
    </div>
  );
}

function HangingTabs() {
  const [reset, setReset] = useState(0);
  return (
    <main className={styles.frame}>
      <Button
        variant="ghost"
        className={styles.reset}
        onClick={() => {
          setReset((previous) => previous + 1);
        }}
      >
        Reset demo
      </Button>
      <div className={styles.stage}>
        <div className={styles.grid}>
          <Case label="Waiting on you: answer it">
            <RefundTask key={reset} />
          </Case>
          <Case label="Waiting on Dana">
            <FaceTabTask
              {...taskDetails(invoice)}
              recipient={{
                state: "waiting",
                who: finance.name,
                age: invoice.age,
              }}
            />
          </Case>
          <Case label="Waiting on Miles">
            <FaceTabTask {...waitingOnMiles} />
          </Case>
          <Case label="Handed to Miles">
            <FaceTabTask
              {...taskDetails(calls)}
              progress="Elena handed the question to Miles"
              recipient={{ state: "handed", who: partner.who, age: "5 min" }}
            />
          </Case>
          <Case label="Worst case">
            <FaceTabTask {...worst} />
          </Case>
        </div>
      </div>
    </main>
  );
}

export const Tab: Story = { render: () => <HangingTabs /> };

export const Chip: Story = {
  render: () => (
    <main className={styles.frame}>
      <div className={cx(styles.stage, styles.narrow)}>
        <Tray>
          <TrayHeader icon={ListChecks} heading={<h2>Tasks</h2>} />
          <Card>
            <ul className={styles.rows} role="list">
              <li>
                <TaskTitle entry={invoice} />
                <FaceTab variant="chip" state="waiting" who={finance.name} />
              </li>
              <li>
                <TaskTitle entry={refunds} />
                <StatusLabel object="task" state="working" />
              </li>
              <li>
                <TaskTitle entry={calls} />
                <FaceTab variant="chip" state="handed" who={partner.who} />
              </li>
              <li>
                <TaskTitle entry={partnerKit} />
                <StatusLabel object="task" state="failed" />
              </li>
            </ul>
          </Card>
        </Tray>
      </div>
    </main>
  ),
};

function TaskTitle({ entry }: { entry: { key: string; title: string } }) {
  return (
    <span className={styles.rowTitle}>
      <span className={styles.key}>{entry.key}</span> {entry.title}
    </span>
  );
}

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell space="research" section="Tasks">
      <RefundTask />
      <FaceTabTask {...waitingOnMiles} />
    </PhoneStoryShell>
  ),
};

export const Answered: Story = {
  render: () => (
    <main className={styles.frame}>
      <div className={cx(styles.stage, styles.standalone)}>
        <RefundTask answered />
      </div>
    </main>
  ),
};

export const WorstCase: Story = {
  render: () => (
    <main className={styles.frame}>
      <div className={cx(styles.stage, styles.standalone)}>
        <FaceTabTask {...worst} />
      </div>
    </main>
  ),
};

export const Disabled: Story = {
  render: () => (
    <main className={styles.frame}>
      <div className={cx(styles.stage, styles.standalone)}>
        <RefundTask disabled />
      </div>
    </main>
  ),
};
