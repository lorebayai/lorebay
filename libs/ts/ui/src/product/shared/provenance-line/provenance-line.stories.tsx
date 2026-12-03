import type { Meta, StoryObj } from "@storybook/react-vite";
import { Check } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Tile } from "../../../primitives/tile";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { agent, person, space, world } from "../../story-data/world";
import { ObjectRef } from "../object-ref";
import { ProvenanceHistory, ProvenanceLine, RelayedDecision } from "./index";
import { ProvenanceUndo } from "./provenance-undo";
import styles from "./provenance-line-stories.module.css";

const meta = {
  title: "Product/Shared/ProvenanceLine",
  component: ProvenanceLine,
} satisfies Meta<typeof ProvenanceLine>;

export default meta;
type Story = StoryObj;

const relayChannel = "in chat, relayed by Lark (ChatGPT)";
const today = world.today.slice(4);

function RecordRef({
  objectKey,
  title,
  spaceId,
}: {
  objectKey: string;
  title: string;
  spaceId: string;
}) {
  return (
    <span className={styles.reference}>
      <ObjectRef href={`#${objectKey}`} objectKey={objectKey} title={title} />{" "}
      <small>{space(spaceId)?.name}</small>
    </span>
  );
}

function fixture<T>(record: T | undefined): T {
  if (record === undefined)
    throw new Error(
      "A provenance line needs the source of the work and its actor.",
    );
  return record;
}

const refund = fixture(world.tasks.find(({ key }) => key === "T-41"));
const rules = fixture(world.tasks.find(({ key }) => key === "T-44"));
const support = fixture(
  world.goals.find(({ name }) => name === "Q4 customer stories"),
);
const hiring = fixture(world.goals.find(({ name }) => name === "Crew launch"));
const dana = fixture(person("dana"));
const miles = fixture(person("miles"));
const quill = fixture(agent("quill"));
const harbor = fixture(agent("harbor"));
const change = fixture(world.requests.find(({ id }) => id === "r4"));
const question = fixture(world.requests.find(({ id }) => id === "r6"));
const tide = fixture(agent(change.agent));

const hiringRef = (
  <RecordRef
    objectKey={hiring.key}
    title={hiring.name}
    spaceId={hiring.space}
  />
);
const couponsRef = (
  <RecordRef objectKey="C-2" title="Old coupons retired" spaceId="crew" />
);

const approval = {
  kind: "action",
  action: "approved",
  actor: "you",
  date: today,
} as const;

function Row({
  label,
  record,
  children,
}: {
  label: string;
  record: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className={styles.row}>
      <span className={styles.label}>{label}</span>
      {record}
      {children}
    </div>
  );
}

function WorstRow() {
  return (
    <Row
      label="Worst case"
      record={
        <RecordRef
          objectKey="T-41"
          title="Überweisung an Müller GmbH, Rechnung 請求書の確認 over $1,240,000.00"
          spaceId="ops"
        />
      }
    >
      <ProvenanceLine
        segments={[
          {
            kind: "agent",
            name: "Reconciliation helper for EMEA",
            forName: "Dana",
          },
          {
            kind: "action",
            action: "approved",
            actor: dana.name,
            date: "Nov 12",
          },
          { kind: "channel", text: relayChannel },
        ]}
      />
    </Row>
  );
}

function TakenBackRow() {
  const [committed, setCommitted] = useState(false);

  return (
    <Row label="Taken back" record={hiringRef}>
      {committed ? (
        <ProvenanceLine
          segments={[
            { kind: "action", action: "Taken back", actor: "you", date: today },
          ]}
        />
      ) : (
        <ProvenanceUndo
          onCommit={() => {
            setCommitted(true);
          }}
        />
      )}
    </Row>
  );
}

export const OneGrayLine: Story = {
  render: () => (
    <Card className={styles.wide}>
      <Row
        label="Agent for a person"
        record={
          <RecordRef
            objectKey={refund.key}
            title={refund.title}
            spaceId={refund.space}
          />
        }
      >
        <ProvenanceLine
          segments={[
            {
              kind: "agent",
              name: harbor.name,
              harness: { harness: harbor.harness },
              forName: "you",
            },
            { kind: "text", text: "4 min ago" },
          ]}
        />
      </Row>
      <Row
        label="A person"
        record={
          <RecordRef
            objectKey={support.key}
            title={support.name}
            spaceId={support.space}
          />
        }
      >
        <ProvenanceLine
          segments={[
            {
              kind: "action",
              action: "written",
              actor: miles.name,
              date: "Nov 14",
            },
          ]}
        />
      </Row>
      <Row label="Chained, four links" record={couponsRef}>
        <ProvenanceLine
          segments={[
            {
              kind: "agent",
              name: quill.name,
              harness: { harness: quill.harness },
              forName: "Priya",
            },
            {
              kind: "action",
              action: "approved",
              actor: dana.name,
              date: "Nov 12",
            },
            {
              kind: "action",
              action: "marked up to date",
              actor: miles.name,
              date: "Nov 19",
            },
            { kind: "channel", text: "on the web" },
          ]}
        />
      </Row>
      <Row label="Each channel" record={hiringRef}>
        <div className={styles.channels}>
          {[
            "on the web",
            "on the step-up page, opened from Claude Code",
            "CLI, elena-laptop",
            "on the card in Claude",
            "in a form in Codex",
            relayChannel,
          ].map((text) => (
            <ProvenanceLine
              key={text}
              segments={[approval, { kind: "channel", text }]}
            />
          ))}
        </div>
      </Row>
      <Row
        label="Came from another task"
        record={
          <RecordRef
            objectKey={rules.key}
            title={rules.title}
            spaceId={rules.space}
          />
        }
      >
        <ProvenanceLine
          segments={[
            {
              kind: "agent",
              name: quill.name,
              harness: { harness: quill.harness },
              forName: "Priya",
            },
            { kind: "channel", text: "from T-5" },
          ]}
        />
      </Row>
      <WorstRow />
      <TakenBackRow />
    </Card>
  ),
};

export const WorstCase: Story = {
  render: () => (
    <Card className={styles.narrow}>
      <WorstRow />
    </Card>
  ),
};

function PersonName({ name, initial }: { name: string; initial: string }) {
  return (
    <span className={styles.actor}>
      <Avatar aria-hidden="true" size="sm">
        <AvatarFallback>{initial}</AvatarFallback>
      </Avatar>
      <strong>{name}</strong>
    </span>
  );
}

export const StackedChain: Story = {
  render: () => (
    <Card className={styles.narrow}>
      <ProvenanceHistory
        record={couponsRef}
        events={[
          {
            id: "written",
            date: "Nov 10",
            dateTime: "2026-11-10",
            actor: (
              <span className={styles.actor}>
                <Tile letter="Q" size="sm" />
                <strong>{quill.name}</strong>
              </span>
            ),
            action: "wrote it for Priya",
            channel: "on the web",
          },
          {
            id: "approved",
            date: "Nov 12",
            dateTime: "2026-11-12",
            actor: <PersonName {...dana} />,
            action: "approved it",
            channel: "on the step-up page, opened from Claude Code",
          },
          {
            id: "reviewed",
            date: "Nov 19",
            dateTime: "2026-11-19",
            actor: <PersonName {...miles} />,
            action: "marked it up to date",
            channel: "CLI, elena-laptop",
          },
          {
            id: "answered",
            date: today,
            dateTime: "2026-11-21",
            actor: <PersonName {...dana} />,
            action: "answered Quill's question",
            channel: relayChannel,
          },
        ]}
      />
    </Card>
  ),
};

const relay = (
  <span className={styles.actor}>
    <Tile letter="L" size="sm" />
    <strong>Lark</strong>
  </span>
);

function Decisions({ phone = false }: { phone?: boolean }) {
  const [revision, setRevision] = useState(0);
  const confirmationPresentation = phone ? "sheet" : "popover";
  const reply = { relay, label: "Your reply, as Lark relayed it" };

  const card = (
    <Card className={styles.decisionCard} key={revision}>
      <RelayedDecision
        title={question.q}
        context={fixture(space(question.space)).name}
        mark={<Tile letter="Q" size="md" />}
        outcome="answered"
        actor="you"
        date={today}
        takenBackDate={today}
        channel={relayChannel}
        reply={{ ...reply, text: fixture(question.options[0]) }}
      />
      <RelayedDecision
        title={`${change.agent}'s change to ${hiring.name}`}
        context={`${fixture(space(change.space)).name} · ${hiring.key}`}
        mark={<Tile letter={fixture(tide.name[0])} size="md" />}
        outcome="approved"
        actor="you"
        date={today}
        takenBackDate={today}
        channel={relayChannel}
        reply={{ ...reply, text: "Yes, move it to Dec 4" }}
        effect={{
          title: "Take back your approval of G-1?",
          description: "Returns it to Proposed and cancels 4 planned tasks.",
        }}
        confirmationPresentation={confirmationPresentation}
      />
    </Card>
  );

  if (phone) {
    return (
      <Tray>
        <TrayHeader icon={Check} heading={<h2>Decisions</h2>} />
        {card}
      </Tray>
    );
  }

  return (
    <div className={styles.decisions}>
      <div className={styles.bar}>
        <span>Tap Not me on either row</span>
        <Button
          type="button"
          size="sm"
          onClick={() => {
            setRevision(revision + 1);
          }}
        >
          Reset
        </Button>
      </div>
      {card}
    </div>
  );
}

export const Decision: Story = { render: () => <Decisions /> };

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell tab="Inbox">
      <Decisions phone />
    </PhoneStoryShell>
  ),
};
