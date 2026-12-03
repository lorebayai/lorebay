import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState, type ReactNode } from "react";
import { within } from "storybook/test";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { ProposalCard, type GoalProposal } from "./proposal-card";
import { launchProposal, pricingProposal } from "./proposal-card.fixtures";
import styles from "./proposal-card-stories.module.css";

const meta = {
  title: "Product/Goals/ProposalCard",
  component: ProposalCard,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof ProposalCard>;

export default meta;
type Story = StoryObj;

type Frame =
  | "waiting"
  | "preview"
  | "edit"
  | "decline"
  | "approved"
  | "changed"
  | "stale"
  | "no-change";

function Stage({
  children,
  compact,
}: {
  children: ReactNode;
  compact?: boolean;
}) {
  return (
    <main className={styles.stage} data-compact={compact || undefined}>
      <VisuallyHidden render={<h1 />}>Goal proposals</VisuallyHidden>
      {children}
    </main>
  );
}

function FieldExample({
  frame = "waiting",
  original = launchProposal,
}: {
  frame?: Frame;
  original?: GoalProposal;
}) {
  const [proposal, setProposal] = useState(original);
  const [dismissed, setDismissed] = useState(false);
  const activeRevision = frame === "changed" ? "2" : original.revision;
  const outcome =
    frame === "approved" || (frame === "no-change" && !dismissed)
      ? frame
      : undefined;
  const initialView =
    frame === "preview" || frame === "edit" || frame === "decline"
      ? frame
      : undefined;
  return (
    <Stage>
      <ProposalCard
        proposal={proposal}
        activeRevision={activeRevision}
        activeGoalVersion={frame === "stale" ? 3 : 2}
        initialView={initialView}
        outcome={outcome}
        receipt={{ by: "Elena", date: "Nov 21" }}
        declinePlaceholder="For example: keep Nov 30, the offer is ready"
        onReadLatest={() => {
          setProposal({ ...original, revision: activeRevision });
        }}
        onDismiss={() => {
          setDismissed(true);
        }}
        onDecision={() => undefined}
      />
    </Stage>
  );
}

export const Waiting: Story = { render: () => <FieldExample /> };
export const PreviewAsApproved: Story = {
  render: () => <FieldExample frame="preview" />,
};
export const EditThenApprove: Story = {
  render: () => <FieldExample frame="edit" />,
};
export const Decline: Story = {
  render: () => <FieldExample frame="decline" />,
};
export const Decided: Story = {
  render: () => <FieldExample frame="approved" />,
};
export const ChangedSinceYouOpenedIt: Story = {
  render: () => <FieldExample frame="changed" />,
};
function VersionAdvances() {
  const [version, setVersion] = useState(2);
  return (
    <Stage>
      <ProposalCard
        proposal={launchProposal}
        activeRevision={launchProposal.revision}
        activeGoalVersion={version}
        receipt={{ by: "Elena", date: "Nov 21" }}
        declinePlaceholder="For example: keep Nov 30, the offer is ready"
        onReadLatest={() => undefined}
        onDismiss={() => undefined}
        onDecision={() => {
          setVersion(3);
        }}
      />
    </Stage>
  );
}

export const VersionAdvancesAfterApproval: Story = {
  render: () => <VersionAdvances />,
  play: async ({ canvasElement, userEvent }) => {
    await userEvent.click(
      await within(canvasElement).findByRole("button", {
        name: /^Approve version/u,
      }),
    );
  },
};
export const Stale: Story = { render: () => <FieldExample frame="stale" /> };
export const ChangesNothing: Story = {
  render: () => <FieldExample frame="no-change" />,
};

export const Sentence: Story = {
  render: () => (
    <Stage compact>
      <ProposalCard variant="sentence" proposal={launchProposal} />
    </Stage>
  ),
};

export const Redline: Story = {
  render: () => (
    <Stage compact>
      <ProposalCard variant="redline" proposal={pricingProposal} />
    </Stage>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.phone}>
      <PhoneStoryShell
        tab="Inbox"
        inbox={3}
        push={{ back: "Inbox", title: "Goal decision" }}
      >
        <ProposalCard variant="phone" proposal={launchProposal} />
      </PhoneStoryShell>
    </div>
  ),
};

const extended = {
  ...launchProposal,
  goal: "Customer interview round for the International Crew launch and Customer Support team",
  change: {
    ...launchProposal.change,
    deadline: {
      ...launchProposal.change.deadline,
      after:
        "Friday, December 4, after the final interviews and approval by the hiring committee",
    },
    check: {
      ...launchProposal.change.check,
      text: "Hiring manager signs off the offer with HiringCommitteeInternationalPartnerOnboardingAndCustomerSupport",
    },
  },
};

export const WorstCase: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <FieldExample original={extended} />,
};
