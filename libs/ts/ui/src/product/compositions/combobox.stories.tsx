import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronLeft,
  House,
  Inbox,
  Layers,
  Newspaper,
  UserRound,
} from "lucide-react";
import { AppShell } from "../../blocks/shell/app-shell";
import { Button } from "../../primitives/button";
import {
  filterOwner,
  openOwner,
  openStaged,
  opsCandidates,
  OwnerExample,
  ownerCandidates,
  phoneGlobals,
  type PickerCandidate,
  StagedExample,
} from "../../primitives/combobox/combobox.examples";
import appShellStage from "../../blocks/shell/app-shell/app-shell-stories.module.css";
import { cx } from "../../styles/cx";
import styles from "../../primitives/combobox/combobox.stories.module.css";
import { ActorMark } from "../shared/actor-mark";
import { AgentMark } from "../shared/agent-mark";
import { StatusLabel } from "../shared/status-label";
import { agent, person, space, world } from "../story-data/world";

const meta = {
  title: "Product/Compositions/Combobox",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const goal = world.goals.find(({ name }) => name === "Vendor payments");
const finance = space("ops");
const ops = space("research");
if (!goal || !finance || !ops)
  throw new Error("The owner picker needs a sample goal and spaces.");

const goalContext = {
  goal: goal.name,
  context: `${finance.name} · due ${goal.due}`,
  organization: world.org.name,
  status: <StatusLabel object="goal" state={goal.state} />,
};
const tone = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

const phoneTabs = [
  { id: "home", label: "Home", icon: House },
  { id: "inbox", label: "Inbox", icon: Inbox, count: 3 },
  { id: "feed", label: "Feed", icon: Newspaper },
  { id: "spaces", label: "Spaces", icon: Layers, current: true },
  { id: "me", label: "Me", icon: UserRound },
] as const;

function candidateName(candidate: PickerCandidate) {
  if (candidate.invited) return candidate.name;
  return candidate.kind === "agent"
    ? (agent(candidate.id)?.name ?? candidate.name)
    : (person(candidate.id)?.name ?? candidate.name);
}

function productRow(candidate: PickerCandidate) {
  if (candidate.kind === "agent") {
    const data = agent(candidate.id);
    return (
      <AgentMark
        name={candidate.name}
        tone={data && tone[data.tint]}
        harness={candidate.harness}
        variant="picker"
        nested
      />
    );
  }
  return (
    <ActorMark
      actor={{
        kind: "person",
        name: candidate.name,
        state: candidate.invited ? "invited" : undefined,
      }}
    />
  );
}

function GoalOwner({
  worst = false,
  phone = false,
}: {
  worst?: boolean;
  phone?: boolean;
}) {
  const candidates = ownerCandidates(worst).map((candidate) => ({
    ...candidate,
    name: worst ? candidate.name : candidateName(candidate),
  }));
  const picker = (
    <OwnerExample
      {...goalContext}
      phone={phone}
      candidates={candidates}
      row={productRow}
    />
  );
  if (!phone)
    return <main style={{ padding: "var(--space-md)" }}>{picker}</main>;
  return (
    <AppShell
      className={cx(appShellStage.stage, styles.phoneShell)}
      areas={phoneTabs}
      phoneTabs={phoneTabs}
      breadcrumb={goalContext.context}
      phoneIdentity={() => null}
      search={() => null}
      back={
        <Button variant="ghost" leadingIcon={ChevronLeft}>
          Goals
        </Button>
      }
    >
      {picker}
    </AppShell>
  );
}

function OpsPicker({ worst = false }: { worst?: boolean }) {
  const candidates = opsCandidates(worst).map((candidate) => ({
    ...candidate,
    name: worst ? candidate.name : candidateName(candidate),
    harness: agent(candidate.id)?.harness ?? candidate.harness,
  }));
  return (
    <main style={{ padding: "var(--space-md)" }}>
      <StagedExample
        candidates={candidates}
        row={productRow}
        space={ops?.name}
      />
    </main>
  );
}

export const Owner: Story = { render: () => <GoalOwner />, play: openOwner };
export const OwnerFiltered: Story = {
  render: () => <GoalOwner />,
  play: ({ canvasElement }) => filterOwner(canvasElement, "m"),
};
export const OwnerNoMatch: Story = {
  render: () => <GoalOwner />,
  play: ({ canvasElement }) => filterOwner(canvasElement, "zed"),
};
export const OwnerWorst: Story = {
  render: () => <GoalOwner worst />,
  play: openOwner,
};
export const Staged: Story = { render: () => <OpsPicker />, play: openStaged };
export const StagedWorst: Story = {
  render: () => <OpsPicker worst />,
  play: openStaged,
};
export const OnPhone: Story = {
  globals: phoneGlobals,
  render: () => <GoalOwner phone />,
  play: openOwner,
};
export const OnPhoneWorst: Story = {
  globals: phoneGlobals,
  render: () => <GoalOwner phone worst />,
  play: openOwner,
};
export const PhoneClosed: Story = {
  globals: phoneGlobals,
  render: () => <GoalOwner phone />,
};
