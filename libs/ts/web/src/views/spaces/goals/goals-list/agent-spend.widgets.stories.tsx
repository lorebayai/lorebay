import {
  AgentSpend,
  HomeAgentSpend,
  type AgentSpendProps,
  type AgentSpendRecord,
} from "@lorebay/ui/agent-spend";
import { storyAgentSpendInput, world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import {
  agentSpendRecords as records,
  agentSpendKnown as known,
  agentSpendIntervalOnly as intervalOnly,
  agentSpendPartial as partial,
} from "../../../../sample/agent-spend";
import { contributors, spaces } from "../../../../sample/home";

const meta = {
  title: "Spaces/Goals/Widgets/Agent spend",
  component: AgentSpend,
  args: storyAgentSpendInput,
} satisfies Meta<typeof AgentSpend>;
export default meta;
type Story = StoryObj<typeof meta>;

const phone = { viewport: { value: "phone", isRotated: false } };
export const Medium: Story = {
  name: "Medium",
  args: { size: "M", records },
};

export const KnownIntervals: Story = {
  name: "Known intervals",
  args: { size: "M", records: known },
};

export const Small: Story = {
  name: "Small",
  args: { size: "S", records },
};

export const Phone: Story = {
  name: "Phone",
  args: { size: "phone", records },
  globals: phone,
};

export const IntervalOnly: Story = {
  name: "Interval without a daily amount",
  args: { size: "M", records: intervalOnly },
};

export const PartialInterval: Story = {
  name: "Interval crossing the chart window",
  args: { size: "M", records: partial },
};

function ScopedSpend(args: AgentSpendProps) {
  const [scoped, setScoped] = useState(true);
  const ops = world.spaces.find(({ id }) => id === "ops");
  const scope =
    scoped && ops
      ? [
          {
            id: ops.id,
            label: ops.name,
            onClear: () => {
              setScoped(false);
            },
          },
        ]
      : undefined;
  return (
    <AgentSpend {...args} scope={scope} scopeIds={scope?.map(({ id }) => id)} />
  );
}

export const Scoped: Story = {
  name: "Scoped",
  args: { size: "L", records: known },
  render: (args) => <ScopedSpend {...args} />,
};

function HomeSpend({
  sponsor,
  phone = false,
  reports = known,
}: {
  sponsor: string;
  phone?: boolean;
  reports?: readonly AgentSpendRecord[];
}) {
  const spend = world.agents
    .filter((agent) => agent.sponsor === sponsor)
    .map(({ id, name, space }) => ({
      id,
      name,
      space,
      visible: true,
      record: reports.find((report) => report.id === id),
    }));
  return (
    <HomeAgentSpend
      spaces={spaces}
      contributors={contributors}
      size="M"
      phone={phone}
      onOpen={() => undefined}
      data={{ spend, spendDays: storyAgentSpendInput.days }}
    />
  );
}

export const AlexHome: Story = {
  name: "Alex's Home",
  render: () => <HomeSpend sponsor="Alex Novak" />,
};

export const AlexHomePhone: Story = {
  name: "Alex's Home phone",
  render: () => <HomeSpend sponsor="Alex Novak" phone />,
  globals: phone,
};

export const PriyaHome: Story = {
  name: "Priya's Home",
  render: () => <HomeSpend sponsor="Priya Nair" />,
};

export const PriyaHomePhone: Story = {
  name: "Priya's Home phone",
  render: () => <HomeSpend sponsor="Priya Nair" phone />,
  globals: phone,
};

export const HomeIntervalOnly: Story = {
  name: "Home interval without a daily amount",
  render: () => <HomeSpend sponsor="Priya Nair" reports={intervalOnly} />,
};

export const HomePartialInterval: Story = {
  name: "Home interval crossing the chart window",
  render: () => <HomeSpend sponsor="Priya Nair" reports={partial} />,
};
