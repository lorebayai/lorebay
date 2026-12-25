import type { Meta, StoryObj } from "@storybook/react-vite";
import { MessageSquare } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Link } from "../../../primitives/link";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { world } from "../../story-data/world";
import {
  ReceiptRow,
  type ReceiptRowProps,
  type ReceiptTime,
  type SuggestionReceipt,
} from "./receipt-row";
import styles from "./receipt-row-stories.module.css";

const meta = {
  title: "Product/Requests/ReceiptRow",
  component: ReceiptRow,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof ReceiptRow>;

export default meta;
type Story = StoryObj;

function person(id: string): ReceiptRowProps["author"] {
  const member = world.people.find((person) => person.id === id);
  if (!member)
    throw new Error("A suggestion receipt needs the person who wrote it.");
  return { kind: "person", name: member.name, initials: member.initial };
}

const agentTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function agent(id: string): ReceiptRowProps["recipient"] {
  const recipient = world.agents.find((agent) => agent.id === id);
  if (!recipient)
    throw new Error("A suggestion receipt needs the agent who received it.");
  return {
    name: recipient.name,
    tone: agentTones[recipient.tint],
    harness: recipient.harness,
  };
}

const suggestion = {
  author: person("miles"),
  recipient: agent("harbor"),
  suggestion: "Check #4790 first",
  anchor: "Order #4790 matched",
} satisfies Pick<
  ReceiptRowProps,
  "author" | "recipient" | "suggestion" | "anchor"
>;

function clock(label: string, dateTime: string): ReceiptTime {
  return { label, dateTime };
}

const sent = clock("10:12 AM", "10:12");
const pickedUp = clock("10:20 AM", "10:20");
const readBack = {
  text: "Understood as: re-check order #4790 before the others",
};

const takenUp: SuggestionReceipt = {
  stage: "addressed",
  sent,
  pickedUp,
  readBack,
  time: clock("10:26 AM", "10:26"),
  result: { label: "Re-pulled #4790", href: "#ref-T-41" },
};

const declined = {
  stage: "not-taken-up",
  sent,
  pickedUp,
  readBack: {},
  time: clock("10:21 AM", "10:21"),
  reason:
    "Order #4790 is already matched; checking it again would redo all 14 orders.",
} satisfies SuggestionReceipt;

const waiting = {
  stage: "not-picked-up",
  sent: clock("7:20 AM", "07:20"),
  wait: { label: "3 h", dateTime: "PT3H" },
  lastCall: {
    summary: "Quill's last call 4 h ago",
    trail: "Quill's last call was 4 h ago",
  },
} satisfies SuggestionReceipt;

function SuggestionCard({ children }: { children: ReactNode }) {
  return (
    <Tray>
      <TrayHeader icon={MessageSquare} heading={<h2>Suggestion</h2>} />
      <Card>{children}</Card>
    </Tray>
  );
}

function Example({
  caption,
  children,
}: {
  caption: string;
  children: ReactNode;
}) {
  return (
    <div className={styles.example}>
      <p className={styles.caption}>{caption}</p>
      <SuggestionCard>{children}</SuggestionCard>
    </div>
  );
}

function LongSuggestion() {
  return (
    <ReceiptRow
      {...suggestion}
      recipient={{ name: "Reconciliation helper for EMEA", tone: "tint-1" }}
      suggestion="Überweisung an Müller GmbH: bitte zuerst prüfen, bevor die anderen 99+ Zahlungen abgeglichen werden"
      anchor="請求書の確認"
      receipt={{
        ...declined,
        reason:
          "The Überweisung an Müller GmbH for $1,240,000.00 is already settled, 請求書の確認 is complete, and checking it again would redo the 99+ payments the helper already matched this morning.",
      }}
    />
  );
}

function nextCall(receipt: SuggestionReceipt): SuggestionReceipt | undefined {
  switch (receipt.stage) {
    case "sent":
      return { stage: "picked-up", sent, pickedUp };
    case "picked-up":
      return { stage: "read-back", sent, pickedUp, readBack };
    case "read-back":
      return takenUp;
    default:
      return undefined;
  }
}

function LiveSuggestion({
  variant,
  phone = false,
}: {
  variant: "line" | "trail";
  phone?: boolean;
}) {
  const [receipt, setReceipt] = useState<SuggestionReceipt>({ stage: "draft" });
  const next = nextCall(receipt);
  const hint = {
    draft: "Send the suggestion first.",
    addressed: "Addressed. Reset to play again.",
    withdrawn: "Withdrawn. Reset to try again.",
  } as const;
  const row = (
    <ReceiptRow
      {...suggestion}
      variant={variant}
      receipt={receipt}
      onSend={() => {
        setReceipt({ stage: "sent", sent });
      }}
      onWithdraw={() => {
        setReceipt({
          stage: "withdrawn",
          sent,
          time: clock("10:14 AM", "10:14"),
        });
      }}
      onCorrect={() => {
        setReceipt((current) =>
          current.stage === "read-back"
            ? { ...current, corrected: true }
            : current,
        );
      }}
    />
  );

  const Stage = phone ? "div" : "main";
  return (
    <Stage className={styles.canvas} data-phone={phone || undefined}>
      <div className={styles.controls}>
        <span>Demo</span>
        <Button
          size="sm"
          disabled={!next}
          focusableWhenDisabled
          onClick={() => {
            if (next) setReceipt(next);
          }}
        >
          Harbor's next call
        </Button>
        {receipt.stage === "draft" ||
        receipt.stage === "addressed" ||
        receipt.stage === "withdrawn" ? (
          <span className={styles.hint}>{hint[receipt.stage]}</span>
        ) : null}
        <Link
          className={styles.reset}
          render={
            <button
              type="button"
              onClick={() => {
                setReceipt({ stage: "draft" });
              }}
            />
          }
        >
          Reset demo
        </Link>
      </div>
      {phone ? (
        <PhoneStoryShell space="research" section="Tasks">
          <Card className={styles.phoneCard}>{row}</Card>
        </PhoneStoryShell>
      ) : (
        <div className={styles.stage}>
          <Example
            caption={
              variant === "line"
                ? "Live: send it, then Harbor's next call"
                : "Live, the same suggestion"
            }
          >
            {row}
          </Example>
          <Example
            caption={
              variant === "line"
                ? "Not taken up, with the reason quoted"
                : "Not taken up"
            }
          >
            <ReceiptRow {...suggestion} variant={variant} receipt={declined} />
          </Example>
          <Example
            caption={
              variant === "line"
                ? "Not picked up: the wait in words"
                : "Not picked up"
            }
          >
            <ReceiptRow
              author={person("priya")}
              recipient={agent("quill")}
              suggestion="Keep the yearly price first"
              anchor="Pricing page copy"
              variant={variant}
              receipt={waiting}
            />
          </Example>
          {variant === "line" && (
            <Example caption="Worst case">
              <LongSuggestion />
            </Example>
          )}
        </div>
      )}
    </Stage>
  );
}

export const OneLine: Story = {
  render: () => <LiveSuggestion variant="line" />,
};

export const Trail: Story = {
  render: () => <LiveSuggestion variant="trail" />,
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <LiveSuggestion variant="trail" phone />,
};

export const WorstCase: Story = {
  render: () => (
    <main className={styles.canvas}>
      <div className={styles.stage}>
        <Example caption="Worst case">
          <LongSuggestion />
        </Example>
      </div>
    </main>
  ),
};
