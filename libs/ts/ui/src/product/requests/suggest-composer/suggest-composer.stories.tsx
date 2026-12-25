import type { Meta, StoryObj } from "@storybook/react-vite";
import { ListChecks, Target } from "lucide-react";
import { useRef, useState } from "react";
import { within } from "storybook/test";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { world } from "../../story-data/world";
import { AnchorChipList } from "../anchor-chip";
import {
  couponAnchor,
  orderAnchor,
  refundsAnchor,
} from "../anchor-chip/anchor-fixtures";
import type { ReceiptTime } from "../receipt-row";
import {
  SuggestComposer,
  SuggestComposerViewerNotice,
  type SuggestionKind,
} from "./suggest-composer";
import styles from "./suggest-composer-stories.module.css";

const meta = {
  title: "Product/Requests/SuggestComposer",
  component: SuggestComposer,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof SuggestComposer>;

export default meta;
type Story = StoryObj;

type Agent = "harbor" | "quill";
type Frame =
  "closed" | "open" | "kind" | "change" | "sending" | "sent" | "viewer";

const fixtures = {
  harbor: {
    heading: "Checked and found",
    icon: ListChecks,
    before: { label: "Order totals match the store export" },
    selected: { label: orderAnchor.title, reference: orderAnchor.recordKey },
    after: { label: "6 orders over the $500 cap" },
    anchors: [orderAnchor, refundsAnchor],
    first: "Check #4790 first",
    forViewer: true,
  },
  quill: {
    heading: "Crew pricing page checks",
    icon: Target,
    before: { label: "One discount rule per plan", reference: "C-1" },
    selected: { label: couponAnchor.title, reference: couponAnchor.recordKey },
    after: { label: "Pricing page matches the rules", reference: "C-3" },
    anchors: [couponAnchor],
    first: "Look at C-2 first",
    forViewer: false,
  },
};

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const sent: ReceiptTime = { label: "10:12 AM", dateTime: "10:12" };
const withdrawn: ReceiptTime = { label: "10:14 AM", dateTime: "10:14" };

function NearbyRow({
  label,
  reference,
}: {
  label: string;
  reference?: string;
}) {
  return (
    <li className={styles.nearby}>
      <span>{label}</span>
      {reference && <span className={styles.reference}>{reference}</span>}
    </li>
  );
}

function Scenario({
  selected = "harbor",
  frame = "open",
  worstCase = false,
  rejectFirst = false,
  canSwitch = false,
  phone = false,
}: {
  selected?: Agent;
  frame?: Frame;
  worstCase?: boolean;
  rejectFirst?: boolean;
  canSwitch?: boolean;
  phone?: boolean;
}) {
  const [agentId, setAgentId] = useState(selected);
  const attempts = useRef(0);
  const fixture = fixtures[agentId];
  const agent = world.agents.find((agent) => agent.id === agentId);
  const goal = world.goals.find((goal) => goal.agent === agent?.name);
  if (!agent || !goal)
    throw new Error(
      "A goal suggestion needs both the recipient and the goal it targets.",
    );

  const prefill: Record<SuggestionKind, string> = {
    first: fixture.first,
    reorder: "Do this one before the others: ",
    add: "Add work: ",
    drop: "Drop work: ",
    change: "Change the goal: ",
  };
  const kind =
    frame === "change"
      ? "change"
      : frame === "kind" || frame === "sent" || frame === "sending"
        ? "first"
        : null;

  const content = (
    <>
      {canSwitch && (
        <div className={styles.switcher}>
          <Button
            aria-pressed={agentId === "harbor"}
            onClick={() => {
              setAgentId("harbor");
            }}
          >
            Harbor
          </Button>
          <Button
            aria-pressed={agentId === "quill"}
            onClick={() => {
              setAgentId("quill");
            }}
          >
            Quill
          </Button>
        </div>
      )}
      <Tray>
        <TrayHeader heading={<h1>{fixture.heading}</h1>} icon={fixture.icon} />
        <Card size="tight">
          <div>
            <ul className={styles.rows} role="list">
              <NearbyRow {...fixture.before} />
              <li>
                <SuggestComposer
                  contextId={fixture.selected.reference}
                  agent={{
                    id: agent.id,
                    name: worstCase
                      ? "Reconciliation helper for North America and Europe"
                      : agent.name,
                    tone: tones[agent.tint],
                    harness: agent.harness,
                  }}
                  subject={
                    worstCase
                      ? {
                          label:
                            "Reconcile Überweisung-an-Müller-GmbH-2026-international-adjustments.xlsx before matching the other 99+ payments",
                          reference: fixture.selected.reference,
                        }
                      : fixture.selected
                  }
                  goal={{
                    key: goal.key,
                    name: goal.name,
                    owner: goal.owner,
                    forViewer: fixture.forViewer,
                  }}
                  prefill={prefill}
                  initialAnchorIds={fixture.anchors.map(({ id }) => id)}
                  renderAnchors={({
                    anchorIds,
                    onRemove,
                    disabled,
                    presentation,
                    focusFallback,
                  }) => (
                    <AnchorChipList
                      className={styles.anchors}
                      anchors={fixture.anchors.filter(({ id }) =>
                        anchorIds.includes(id),
                      )}
                      onRemove={onRemove}
                      disabled={disabled}
                      size={presentation === "sheet" ? "phone" : "regular"}
                      focusFallback={focusFallback}
                    />
                  )}
                  initialDraft={
                    kind ? { kind, text: prefill[kind] } : undefined
                  }
                  defaultOpen={frame !== "closed" && frame !== "viewer"}
                  viewer={frame === "viewer"}
                  initialReceipt={
                    frame === "sent"
                      ? { id: "suggestion", status: { stage: "sent", sent } }
                      : undefined
                  }
                  onSend={async (submission) => {
                    if (frame === "sending") return new Promise(() => {});
                    await new Promise<void>((resolve) =>
                      window.setTimeout(resolve, 700),
                    );
                    if (rejectFirst && attempts.current++ === 0)
                      throw new Error("Send failed");
                    return { id: `suggestion:${submission.contextId}`, sent };
                  }}
                  onWithdraw={() => Promise.resolve(withdrawn)}
                />
              </li>
              <NearbyRow {...fixture.after} />
            </ul>
            {frame === "viewer" && <SuggestComposerViewerNotice />}
          </div>
        </Card>
      </Tray>
    </>
  );

  return phone ? (
    <PhoneStoryShell
      space={agentId === "quill" ? "crew" : "research"}
      section={agentId === "quill" ? "Goals" : "Tasks"}
    >
      {content}
    </PhoneStoryShell>
  ) : (
    <main className={styles.stage}>{content}</main>
  );
}

function story(selected: Agent, frame: Frame): Story {
  return {
    render: () => <Scenario selected={selected} frame={frame} />,
    play:
      frame === "sending"
        ? async ({ canvasElement }) => {
            const pane = within(canvasElement.ownerDocument.body);
            const send = await pane.findByRole("button", {
              name: /^Send$/u,
            });
            send.click();
          }
        : undefined,
  };
}

export const HarborClosed = story("harbor", "closed");
export const HarborOpen = story("harbor", "open");
export const HarborKindChosen = story("harbor", "kind");
export const HarborChangeTheGoal = story("harbor", "change");
export const HarborSending = story("harbor", "sending");
export const HarborSent = story("harbor", "sent");
export const HarborViewer = story("harbor", "viewer");
export const QuillClosed = story("quill", "closed");
export const QuillOpen = story("quill", "open");
export const QuillKindChosen = story("quill", "kind");
export const QuillChangeTheGoal = story("quill", "change");
export const QuillSending = story("quill", "sending");
export const QuillSent = story("quill", "sent");
export const QuillViewer = story("quill", "viewer");

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Scenario phone />,
};

export const QuillOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Scenario selected="quill" phone />,
};

export const WorstCase: Story = { render: () => <Scenario worstCase /> };

export const RetryAndChangeContext: Story = {
  render: () => <Scenario frame="closed" rejectFirst canSwitch />,
};
