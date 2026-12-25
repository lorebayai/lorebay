import { phoneTaskRows } from "../story-data/task-list-examples";
import { refundRequestDetails } from "../story-data/work-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { PhoneSheetExample } from "../../patterns/phone-sheet/phone-sheet.examples";
import { HarnessLogo } from "../agents/harness-logo";
import { RequestRow } from "../requests/request-row";
import { ActorMark } from "../shared/actor-mark";
import { AgentMark } from "../shared/agent-mark";
import { StatusLabel } from "../shared/status-label";
import { storyTaskStatus } from "../story-data/task-status";
import { agent, space, world } from "../story-data/world";

const refund = world.requests.find((entry) => entry.id === "r2");
const harbor = refund && agent(refund.agent);
const ops = refund && space(refund.space);
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

if (!refund || !harbor || !ops) {
  throw new Error(
    "The phone sheet needs a sample request, its agent and space.",
  );
}

const asker = {
  name: harbor.name,
  tone: tones[harbor.tint],
  harness: harbor.harness,
};

const [phoneTask, ...otherTasks] = phoneTaskRows;
if (!phoneTask) throw new Error("The phone sheet needs a sample task to open.");

const meta = {
  title: "Product/Compositions/PhoneSheet",
  component: PhoneSheetExample,
  parameters: { layout: "fullscreen" },
  args: {
    source: [phoneTask, ...otherTasks],
    request: {
      question: refund.q,
      details: refundRequestDetails,
      options: "options" in refund ? refund.options.slice(0, 2) : [],
    },
    parts: {
      rowStatus: (state, task) => (
        <StatusLabel
          {...storyTaskStatus(state)}
          who={task.waitingOn}
          viewer={world.me.name}
        />
      ),
      rowAgent: ({ agent: name }) =>
        name && <AgentMark name={name} harness={agent(name)?.harness} />,
      taskContext: (state, task) => (
        <>
          <ActorMark
            actor={{ kind: "agent", name: task.agent ?? asker.name }}
          />{" "}
          <HarnessLogo
            harness={task.agent && agent(task.agent)?.harness}
            namedBy={task.agent ?? asker.name}
          />{" "}
          for {task.agent && agent(task.agent)?.sponsor} · {state}
        </>
      ),
      questionContext: `${asker.name} · ${ops.name} · ${refund.fig} · ${refund.age}`,
      request: (answerControl, answered) => (
        <RequestRow
          request={{
            kind: refund.kind,
            question: refund.q,
            space: ops.name,
            age: refund.age,
            asker,
            figure: refund.fig,
          }}
          actions={answered ? undefined : answerControl}
          result={answered ? answerControl : undefined}
        />
      ),
    },
  },
} satisfies Meta<typeof PhoneSheetExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Anchored: Story = {};
export const Question: Story = { args: { variant: "question" } };
export const TallQuestion: Story = {
  args: { variant: "question", tall: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const OpenFromRow: Story = { args: { defaultOpen: false } };
