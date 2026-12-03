import type { Meta, StoryObj } from "@storybook/react-vite";
import { MessageSquare, Users } from "lucide-react";
import type { ReactNode } from "react";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { agent, person, world } from "../../story-data/world";
import {
  ActorMark,
  ActorMention,
  ActorStack,
  type ActorIdentity,
} from "./actor-mark";
import styles from "./actor-mark-stories.module.css";

const meta = {
  title: "Product/Shared/ActorMark",
  component: ActorMark,
} satisfies Meta<typeof ActorMark>;
export default meta;

type Story = StoryObj;
type Person = Extract<ActorIdentity, { kind: "person" }> & { id: string };
type Agent = Extract<ActorIdentity, { kind: "agent" }> & { id: string };

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function worldPerson(id: string): Person {
  const record = person(id);
  if (!record)
    throw new Error("Actor marks require a person in the sample cast");
  return {
    kind: "person",
    id: record.id,
    name: record.name,
    initials: record.initial,
  };
}

function worldAgent(id: string): Agent {
  const record = agent(id);
  if (!record)
    throw new Error("Actor marks require an agent in the sample cast");
  return {
    kind: "agent",
    id: record.id,
    name: record.name,
    tone: tones[record.tint],
  };
}

const dana = worldPerson("dana");
const elena = worldPerson(world.me.person);
const remy = {
  kind: "person",
  id: "remy",
  name: "Remy Vale",
  initials: "R",
  state: "invited",
} satisfies Person;
const alex = { ...worldPerson("alex"), state: "removed" } satisfies Person;
const priya = worldPerson("priya");
const harbor = worldAgent("harbor");
const tide = worldAgent("tide");
const longAgent: ActorIdentity = {
  kind: "agent",
  name: "Reconciliation helper for EMEA",
  tone: "tint-2",
};
const oneLetter: ActorIdentity = { kind: "person", name: "J" };

const longMention = "Reconciliation-helper-for-EMEA-Müller-GmbH";

function Sample({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className={styles.row}>
      <span className={styles.label}>{label}</span>
      {children}
    </div>
  );
}

export const Inline: Story = {
  render: () => (
    <Card className={styles.samples}>
      <Sample label="Person">
        <ActorMark actor={dana} />
      </Sample>
      <Sample label="Agent">
        <ActorMark actor={harbor} />
      </Sample>
      <Sample label="You">
        <ActorMark actor={elena} viewer />
      </Sample>
      <Sample label="Invited">
        <ActorMark actor={remy} />
      </Sample>
      <Sample label="Removed">
        <ActorMark actor={alex} />
      </Sample>
      <Sample label="Worst case">
        <ActorMark actor={longAgent} />
      </Sample>
      <Sample label="One letter">
        <ActorMark actor={oneLetter} />
      </Sample>
    </Card>
  ),
};

export const MentionChip: Story = {
  render: () => (
    <Card className={styles.samples}>
      <Sample label="Person">
        <p className={styles.comment}>
          Does the merged rule keep the student discount?{" "}
          <ActorMention name="Dana" /> can you check line 3?
        </p>
      </Sample>
      <Sample label="Agent">
        <p className={styles.comment}>
          <ActorMention name={harbor.name} variant="agent" tone={harbor.tone} />{" "}
          already pulled the orders, so <ActorMention name="Miles" /> can start.
        </p>
      </Sample>
      <Sample label="Removed">
        <p className={styles.comment}>
          Ask <ActorMention name="Alex" variant="removed" /> about the user
          count.
        </p>
      </Sample>
      <Sample label="Worst case">
        <p className={styles.comment}>
          <ActorMention name={longMention} variant="removed" /> has the file.
        </p>
      </Sample>
    </Card>
  ),
};

export const MixedStack: Story = {
  render: () => (
    <Card className={styles.samples}>
      <Sample label="Here now">
        <ActorStack actors={[dana, elena]} summary="Dana, Elena here" />
      </Sample>
      <Sample label="People and agent">
        <ActorStack
          actors={[dana, elena, harbor]}
          summary="Dana, Elena and Harbor"
        />
      </Sample>
      <Sample label="Many">
        <ActorStack
          actors={[dana, priya, harbor, tide]}
          extraCount={99}
          summary="Dana, Priya and 99+ more"
        />
      </Sample>
    </Card>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell tab="Spaces">
      <div className={styles.phone}>
        <Tray>
          <TrayHeader icon={Users} heading={<h2>Who's involved</h2>} />
          <Card>
            <ul className={styles.list} role="list">
              <li className={styles.row}>
                <ActorMark actor={dana} />
              </li>
              <li className={styles.row}>
                <ActorMark actor={harbor} />
              </li>
              <li className={styles.row}>
                <ActorMark actor={elena} viewer />
              </li>
              <li className={styles.row}>
                <ActorMark actor={remy} />
              </li>
              <li className={styles.row}>
                <ActorMark actor={longAgent} />
              </li>
            </ul>
          </Card>
        </Tray>
        <Tray>
          <TrayHeader icon={MessageSquare} heading={<h2>Comment</h2>} />
          <Card>
            <p className={styles.comment}>
              <ActorMention name="Priya" /> yes, line 3.{" "}
              <ActorMention
                name={harbor.name}
                variant="agent"
                tone={harbor.tone}
              />{" "}
              will update it.
            </p>
          </Card>
        </Tray>
      </div>
    </PhoneStoryShell>
  ),
};
