import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn } from "storybook/test";
import { Link } from "../../../primitives/link";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { scenarioAgents } from "../../story-data/scenario-cast";
import { world } from "../../story-data/world";
import { AgentRow, AgentStatus } from "./agent-row";
import styles from "./agent-row-stories.module.css";

const entry = world.agents.find(({ id }) => id === "lark");
if (!entry) throw new Error("The agent row requires a sample agent.");
const agent = {
  name: entry.name,
  harness: entry.harness,
  tone: "tint-1" as const,
};

const meta = {
  title: "Product/Widgets/AtWorkNow/Agent row",
  decorators: [
    (Story) => (
      <main className={styles.specimen}>
        <VisuallyHidden render={<h1 />}>Agent row</VisuallyHidden>
        <Story />
      </main>
    ),
  ],
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

export const Working: Story = {
  render: () => (
    <AgentRow
      variant="roster"
      agent={agent}
      line="Drafting the launch note"
      status={{ label: "Working", tone: "working" }}
      activity={{
        max: 6,
        points: [
          { id: "9", label: "9 AM", value: 0 },
          { id: "10", label: "10 AM", value: 2 },
          { id: "11", label: "11 AM", value: 1 },
          { id: "12", label: "12 PM", value: 5 },
          { id: "13", label: "1 PM", value: 3 },
          { id: "14", label: "2 PM", value: 2 },
        ],
      }}
    />
  ),
};

export const Selected: Story = {
  render: () => (
    <AgentRow
      variant="roster"
      agent={agent}
      line="Drafting the launch note"
      selected
      status={{ label: "Waiting on you", tone: "waiting" }}
      onOpen={() => undefined}
      onDetails={() => undefined}
      requestOpen
    />
  ),
};

const blocker = world.tasks.find(({ key }) => key === "T-19");
if (!blocker) throw new Error("The blocked agent row requires a sample task.");
const openBlockedAgent = fn();

export const LinkedStatus: Story = {
  render: () => (
    <>
      <AgentRow
        variant="roster"
        agent={agent}
        line={blocker.now}
        status={{ label: "Blocked by a task" }}
        linkedStatus={
          <AgentStatus
            label={
              <span>
                Blocked by{" "}
                <Link variant="prose" href={`#${blocker.id}`}>
                  <bdi>{blocker.key}</bdi>
                </Link>
              </span>
            }
          />
        }
        onOpen={openBlockedAgent}
      />
      <p id={blocker.id}>{blocker.title}</p>
    </>
  ),
  play: async ({ canvas, userEvent }) => {
    const link = canvas.getByRole("link", { name: blocker.key });
    const opener = canvas.getByRole("button", { name: agent.name });
    await expect(link).toHaveAttribute("href", `#${blocker.id}`);
    await expect(opener).toHaveAttribute("title", blocker.now);
    opener.focus();
    await userEvent.keyboard("{Enter}");
    await expect(openBlockedAgent).toHaveBeenCalled();
  },
};

export const WaitingOnPhone: Story = {
  render: () => (
    <AgentRow
      variant="roster"
      phone
      agent={agent}
      status={{ label: "Waiting on you", tone: "waiting" }}
      line="Should the launch note lead with the early findings or the trial?"
      onOpen={() => undefined}
      onDetails={() => undefined}
    />
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const History: Story = {
  render: () => (
    <AgentRow variant="roster" agent={agent} line="by you · Nov&nbsp;25" />
  ),
};

export const HomeRow: Story = {
  render: () => (
    <AgentRow
      variant="home"
      agent={agent}
      status={{ label: "Working", tone: "working" }}
    />
  ),
};

export const WorstCase: Story = {
  render: () => (
    <div className={styles.worst}>
      <AgentRow
        variant="roster"
        phone
        agent={{ ...agent, name: world.worstCase.longNonLatinName }}
        sponsor={world.worstCase.long.name}
        line="The revised supplier receipt is in Accounts-Payable-Reconciler-West"
        wrapLine
        status={{ label: "Failed", tone: "failed" }}
        onOpen={() => undefined}
      />
    </div>
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SpaceWork: Story = {
  render: () => (
    <AgentRow
      variant="work-summary"
      agent={agent}
      work="Checking the launch checklist"
      status={{ label: "Working", tone: "working" }}
    />
  ),
};

export const SpaceWorkOnPhone: Story = {
  render: () => (
    <AgentRow
      variant="work-summary"
      agent={scenarioAgents.internationalLaunch}
      work="Checking the international launch checklist"
      status={{ label: "Working", tone: "working" }}
    />
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const QuietWithSponsorAndDate: Story = {
  render: () => (
    <AgentRow
      variant="roster"
      quiet
      agent={agent}
      sponsor={entry.sponsor}
      trailing="Nov 25"
    />
  ),
};
