import type { Meta, StoryObj } from "@storybook/react-vite";
import { useSyncExternalStore } from "react";
import { Button } from "../../../primitives/button";
import { agent, space, world } from "../../story-data/world";
import type { RequestRowData } from "../../requests/request-row";
import {
  NotMeAction,
  type NotMeActionProps,
  type NotMeEffects,
} from "./not-me-action";
import styles from "./not-me-action.stories.module.css";

const phoneQuery = "(width <= 640px)";

function subscribe(onChange: () => void) {
  const query = window.matchMedia(phoneQuery);
  query.addEventListener("change", onChange);
  return () => {
    query.removeEventListener("change", onChange);
  };
}

function Example(args: NotMeActionProps) {
  const phone = useSyncExternalStore(
    subscribe,
    () => window.matchMedia(phoneQuery).matches,
    () => false,
  );

  return (
    <div
      className={styles.frame}
      data-fixture={
        args.variant === "history"
          ? "history"
          : args.effects
            ? "effects"
            : "direct"
      }
    >
      <NotMeAction
        {...args}
        presentation={args.presentation ?? (phone ? "sheet" : "dialog")}
      />
    </div>
  );
}

function request(id: "r2" | "r4") {
  const record = world.requests.find((item) => item.id === id);
  const asker = record && agent(record.agent);
  if (!record || !asker)
    throw new Error(
      "The handoff needs a request and the agent asking for a decision.",
    );

  const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
  const data: RequestRowData = {
    kind: record.kind,
    question: record.q,
    space: space(record.space)?.name ?? record.space,
    age: record.age,
    figure: record.fig || undefined,
    asker: {
      name: asker.name,
      tone: tones[asker.tint],
      harness: asker.harness,
    },
  };
  return { record, data, asker };
}

function choices(labels: readonly string[]) {
  return (
    <div className={styles.choices}>
      {labels.map((label) => (
        <Button key={label} size="sm">
          {label}
        </Button>
      ))}
    </div>
  );
}

const refund = request("r2");
const deadline = request("r4");
const { goal, change } = deadline.record;
if (!change)
  throw new Error(
    "A deadline decision needs a proposed change to describe its effects.",
  );
const [checkKey, ...checkTitle] = change.adds.split(" ");
if (!checkKey || !change.due[0])
  throw new Error(
    "The deadline effects need the affected check and the original due date.",
  );

const effects: NotMeEffects = {
  goal,
  previousDueDate: change.due[0],
  removedCheck: { key: checkKey, title: checkTitle.join(" ") },
};

const meta = {
  title: "Product/Shared/NotMeAction",
  component: NotMeAction,
  render: Example,
  parameters: { layout: "fullscreen" },
} satisfies Meta<NotMeActionProps>;
export default meta;

type Story = StoryObj<NotMeActionProps>;

const callbacks = {
  onTakeBack: () => undefined,
  onUndo: () => undefined,
};

const direct = {
  ...callbacks,
  decisionId: refund.record.id,
  answer: (
    <>
      You answered <strong>Refund {refund.data.figure}</strong> on{" "}
      <span className={styles.key}>{refund.record.task}</span>
    </>
  ),
  relay: <>relayed by {refund.asker.name} in Claude Code · 3 min ago</>,
  request: refund.data,
  actions: choices(refund.record.options),
} satisfies NotMeActionProps;

const history = {
  ...callbacks,
  decisionId: refund.record.id,
  variant: "history",
  decision: "Approved by you via Claude Code · Nov 20",
  reopeningDate: "Nov 21",
} satisfies NotMeActionProps;

const withEffects = {
  ...callbacks,
  decisionId: deadline.record.id,
  answer: (
    <>
      You approved: <strong>{deadline.record.q.replace(/\?$/, "")}</strong>
    </>
  ),
  relay: <>relayed by {deadline.asker.name} · 1 h ago</>,
  request: deadline.data,
  actions: choices(deadline.record.options),
  effects,
} satisfies NotMeActionProps;

export const Answered: Story = { args: direct };
export const TakenBack: Story = {
  args: { ...direct, initialState: "undo-preview" },
};
export const WaitingAgain: Story = {
  args: { ...direct, initialState: "reopened" },
};
export const DecisionHistory: Story = { args: history };
export const HistoryReopened: Story = {
  args: { ...history, initialState: "reopened" },
};
export const EffectsApproved: Story = { args: withEffects };
export const EffectsAsking: Story = {
  args: { ...withEffects, defaultConfirmOpen: true },
};
export const EffectsTakenBack: Story = {
  args: { ...withEffects, initialState: "undo-preview" },
};
export const EffectsReopened: Story = {
  args: { ...withEffects, initialState: "reopened" },
};
export const OpenOnPhone: Story = {
  ...EffectsAsking,
  args: { ...withEffects, defaultConfirmOpen: true, presentation: "sheet" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Disabled: Story = { args: { ...direct, disabled: true } };
export const LongContent: Story = {
  args: {
    ...direct,
    answer: (
      <>
        You answered{" "}
        <strong>
          Refund the duplicate $1,248,640.00 wire transfer for Müller GmbH
        </strong>{" "}
        on <span className={styles.key}>T-4102938</span>
      </>
    ),
  },
};
