import type { Meta, StoryObj } from "@storybook/react-vite";
import { PhoneSheetExample } from "../../patterns/phone-sheet/phone-sheet.examples";
import { HarnessLogo } from "../agents/harness-logo";
import { RequestRow } from "../requests/request-row";
import { ActorMark } from "../shared/actor-mark";
import { AgentMark } from "../shared/agent-mark";
import { StatusLabel } from "../shared/status-label";
import { agent, person, space, world } from "../story-data/world";

const refund = world.requests.find((entry) => entry.id === "r2");
const harbor = refund && agent(refund.agent);
const ops = refund && space(refund.space);
const miles = person("miles");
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

const meta = {
  title: "Product/Compositions/PhoneSheet",
  component: PhoneSheetExample,
  parameters: { layout: "fullscreen" },
  args: {
    parts: {
      rowStatus: (state) => (
        <StatusLabel
          object="task"
          state={state.toLowerCase() as Lowercase<typeof state>}
          who={state === "Waiting" ? miles?.name : undefined}
          viewer={world.me.name}
        />
      ),
      rowAgent: <AgentMark {...asker} />,
      taskContext: (state) => (
        <>
          <ActorMark
            actor={{ kind: "agent", name: asker.name, tone: asker.tone }}
          />{" "}
          <HarnessLogo harness={asker.harness} /> for {world.me.first} · {state}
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
