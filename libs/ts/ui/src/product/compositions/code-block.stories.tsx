import { internationalOrganization } from "../story-data/scenario-cast";
import { reconciliationSpace } from "../story-data/work-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  CommandExample,
  PhonePromptExample,
  PromptExample,
  ShownOnceExample,
  taskJson,
} from "../../primitives/code-block/code-block.examples";
import { exampleAgentJoinPrompt } from "../story-data/agent-join-prompt";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { space, world } from "../story-data/world";

const meta = { title: "Product/Compositions/CodeBlock" } satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

function JoinPrompt({
  phone = false,
  worst = false,
}: {
  phone?: boolean;
  worst?: boolean;
}) {
  const ops = space("ops");
  if (!ops) throw new Error("The join prompt needs a sample space.");
  const namespace = worst ? internationalOrganization : world.org;
  const name = worst ? reconciliationSpace.name : ops.name;
  const text = exampleAgentJoinPrompt(
    { name, slug: worst ? reconciliationSpace.id : ops.id },
    namespace,
    worst ? reconciliationSpace.joinCode : "ops-48q",
  );
  return phone ? (
    <PhoneStoryShell tab="Spaces" push={{ back: "Ops", title: "Join prompt" }}>
      <PhonePromptExample space={name} text={text} embedded />
    </PhoneStoryShell>
  ) : (
    <PromptExample space={name} text={text} />
  );
}

function RefundRun({ worst = false }: { worst?: boolean }) {
  const task = world.tasks.find(({ key }) => key === "T-41");
  const request = world.requests.find(({ id }) => id === "r2");
  if (!task || !request)
    throw new Error(
      "The run code example needs a sample task and its request.",
    );
  return (
    <ShownOnceExample
      worst={worst}
      taskKey={task.key}
      text={taskJson({
        ...task,
        meanwhile: worst ? request.meanwhile : undefined,
      })}
    />
  );
}

export const SignInFromYourTerminal: Story = {
  render: () => <CommandExample />,
};

export const BringAnAgentIntoOps: Story = { render: () => <JoinPrompt /> };

export const NewRunCode: Story = { render: () => <RefundRun /> };

export const JoinPromptOnPhone: Story = {
  render: () => <JoinPrompt phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorstCaseRun: Story = { render: () => <RefundRun worst /> };

export const WorstCaseJoinPromptOnPhone: Story = {
  ...JoinPromptOnPhone,
  render: () => <JoinPrompt phone worst />,
};
