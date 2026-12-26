import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { Card } from "../../../primitives/card";
import { world } from "../../story-data/world";
import {
  EntityPicker,
  type EntityPickerAgent,
  type EntityPickerPerson,
} from ".";
import styles from "./entity-picker-stories.module.css";

const meta = {
  title: "Product/People/EntityPicker",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;

type Story = StoryObj<typeof meta>;
const elena: EntityPickerPerson = {
  id: "elena",
  name: world.me.name,
  kind: "person",
  self: true,
};
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const firstName = (name: string) => name.split(" ")[0] ?? name;
const choice = ({ id, name }: { id: string; name: string }) =>
  ({ id, name, kind: "person" }) satisfies EntityPickerPerson;
const invitee = { id: "remy", name: "Remy Vale" };
const people: EntityPickerPerson[] = [
  elena,
  ...world.people
    .filter(({ id }) => ["dana", "miles"].includes(id))
    .map(choice),
  choice({ id: "noor", name: "Noor Haddad" }),
  {
    ...choice(invitee),
    disabledReason: `${firstName(invitee.name)} hasn't joined yet`,
  },
];
const agents: EntityPickerAgent[] = world.agents
  .filter(({ id }) => id === "harbor" || id === "tide")
  .map(({ id, name, harness, tint, sponsor }) => ({
    id,
    name,
    harness,
    sponsor,
    tone: tones[tint],
    kind: "agent",
  }));
const { long, short, nonLatin, agent: worstAgentRecord } = world.worstCase;
const worstPeople: EntityPickerPerson[] = [long, short, nonLatin].map(choice);
const worstAgent: EntityPickerAgent = {
  id: worstAgentRecord.id,
  kind: "agent",
  name: worstAgentRecord.name,
  harness: worstAgentRecord.harness,
  sponsor: long.name,
  tone: tones[worstAgentRecord.tint],
};
const viewerIds = new Set(["noor"]);
const ownerChoices = (choices: readonly EntityPickerPerson[]) =>
  choices.map((option) =>
    viewerIds.has(option.id)
      ? {
          ...option,
          disabledReason: `${firstName(option.name)} is a Viewer and can't own a goal`,
        }
      : option,
  );

function Examples({
  active = "owner",
  worst = false,
  disabled = false,
  empty = false,
}: {
  active?: "owner" | "feed" | "none";
  worst?: boolean;
  disabled?: boolean;
  empty?: boolean;
}) {
  const [owner, setOwner] = useState<string | null>(
    empty ? null : worst ? long.id : "elena",
  );
  const [from, setFrom] = useState(
    worst
      ? [long.id, worstAgent.id, nonLatin.id, "harbor", "tide"]
      : ["harbor", "dana"],
  );
  const friends = worst ? [elena, ...worstPeople, ...people.slice(2)] : people;

  return (
    <div className={styles.grid}>
      <div className={styles.example}>
        <h2>One pick · New goal in Customer research</h2>
        <Card className={styles.card}>
          <EntityPicker
            space="Customer research"
            options={empty ? [] : ownerChoices(friends)}
            value={owner}
            onValueChange={setOwner}
            presentation="popover"
            defaultOpen={active === "owner"}
            disabled={disabled}
          />
        </Card>
      </div>
      <div className={styles.example}>
        <h2>Several · Customer research Feed filter</h2>
        <Card className={styles.card}>
          <EntityPicker
            variant="feed"
            space="Customer research"
            options={[
              ...friends,
              ...(worst ? [worstAgent, ...agents] : agents),
            ]}
            value={from}
            onValueChange={setFrom}
            presentation="popover"
            defaultOpen={active === "feed"}
            disabled={disabled}
          />
        </Card>
      </div>
    </div>
  );
}

function Phone() {
  const [owner, setOwner] = useState<string | null>("elena");

  return (
    <div className={styles.phone}>
      <PhoneStoryShell tab="Home" push={{ back: "Goals", title: "New goal" }}>
        <div className={styles.phoneForm}>
          <label>
            <span>Title</span>
            <input defaultValue="Crew launch preview opens everywhere" />
          </label>
          <EntityPicker
            space="Customer research"
            options={ownerChoices(people)}
            value={owner}
            onValueChange={setOwner}
            presentation="sheet"
            defaultOpen
          />
        </div>
      </PhoneStoryShell>
    </div>
  );
}

const highlight =
  (name: string): Story["play"] =>
  async ({ canvas, userEvent }) => {
    await userEvent.hover(canvas.getByRole("option", { name }));
  };

export const Owner: Story = {
  render: () => <Examples />,
  play: highlight("Dana Brooks"),
};

export const Feed: Story = {
  render: () => <Examples active="feed" />,
};

export const NoResults: Story = {
  render: () => <Examples />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(
      canvas.getByRole("combobox", {
        name: "Search people in \u2068Customer research\u2069",
      }),
      "Jo",
    );
  },
};

export const WorstCase: Story = {
  render: () => <Examples worst />,
  play: highlight("Al"),
};

export const WorstCaseFeed: Story = {
  render: () => <Examples worst active="feed" />,
};

export const Closed: Story = {
  render: () => <Examples active="none" />,
};

export const Disabled: Story = {
  render: () => <Examples active="none" disabled />,
};

export const Empty: Story = {
  render: () => <Examples empty />,
};

export const OpenOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Phone />,
};

type EligibilityStoryProps = {
  disabledId?: string;
  removedId?: string;
};

function EligibilityExample({ disabledId, removedId }: EligibilityStoryProps) {
  const [owner, setOwner] = useState<string | null>(elena.id);
  const available = ownerChoices(people)
    .filter(({ id }) => id !== removedId)
    .map((person) =>
      person.id === disabledId
        ? {
            ...person,
            disabledReason: `${person.name} can no longer own a goal`,
          }
        : person,
    );
  return (
    <div className={styles.grid}>
      <Card className={styles.card}>
        <EntityPicker
          space="Customer research"
          options={available}
          value={owner}
          onValueChange={setOwner}
          presentation="popover"
          defaultOpen
        />
      </Card>
    </div>
  );
}

export const ChangingEligibility: StoryObj<typeof EligibilityExample> = {
  args: { disabledId: "", removedId: "" },
  render: (args) => <EligibilityExample {...args} />,
};
