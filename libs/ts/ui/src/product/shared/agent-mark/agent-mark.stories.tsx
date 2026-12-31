import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  Listbox,
  ListboxGroup,
  ListboxGroupLabel,
  ListboxItem,
  ListboxSeparator,
} from "@ui-sdk/react/listbox";
import { Bot } from "lucide-react";
import { expect } from "storybook/test";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { cx } from "../../../styles/cx";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { chineseSample } from "../../story-data/chinese";
import { agent, member, world } from "../../story-data/world";
import { AgentMark, type AgentMarkProps } from "./agent-mark";
import styles from "./agent-mark-stories.module.css";

const meta = {
  title: "Product/Shared/AgentMark",
  component: AgentMark,
} satisfies Meta<typeof AgentMark>;
export default meta;

type Story = StoryObj;

const agentTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function identity(id: string): AgentMarkProps {
  const record = agent(id);
  if (!record)
    throw new Error("Agent marks require an agent in the sample cast");
  return {
    name: record.name,
    harness: record.harness,
    tone: agentTones[record.tint],
  };
}

const pickerPeople = world.people.slice(0, 3).map(({ id }) => {
  const record = member(id);
  if (!record)
    throw new Error(
      "The person picker requires organization memberships in the sample cast",
    );
  return record;
});

const viewer = world.me.name;
const scout = identity("scout");
const harbor = identity("harbor");
const tide = identity("tide");
const alex = world.people.find(({ id }) => id === "alex")?.name;
const lark = identity("lark");
const larkSponsored = { ...lark, sponsor: viewer, viewer };
const scoutWithoutVendor: AgentMarkProps = { name: scout.name };
const scoutCli: AgentMarkProps = {
  ...scoutWithoutVendor,
  tone: "tint-2",
  harness: "Scout CLI",
};
const longName = "Reconciliation helper for EMEA";
const longAgent: AgentMarkProps = {
  name: longName,
  tone: "tint-2",
  harness: scout.harness,
};
const fullHeader: AgentMarkProps = {
  ...scout,
  variant: "header",
  sponsor: alex,
  status: { state: "waiting-you" },
};
const longHeader: AgentMarkProps = {
  ...longAgent,
  variant: "header",
  sponsor: alex,
  status: { state: "blocked", who: "Müller GmbH" },
};

type Specimen = { label: string; mark: AgentMarkProps };

function Samples({ rows, stacked }: { rows: Specimen[]; stacked?: boolean }) {
  return (
    <Card className={styles.samples}>
      {rows.map(({ label, mark }) => (
        <div key={label} className={styles.row}>
          <span className={styles.label}>{label}</span>
          <AgentMark {...mark} stacked={stacked} />
        </div>
      ))}
    </Card>
  );
}

export const Inline: Story = {
  render: () => (
    <Samples
      rows={[
        { label: "Inline", mark: scout },
        { label: "For Elena", mark: larkSponsored },
        {
          label: "With status",
          mark: { ...harbor, status: { state: "working" } },
        },
        {
          label: "Idle 3 d",
          mark: { ...tide, status: { state: "idle", since: "3 d" } },
        },
        { label: "Vendor missing", mark: scoutWithoutVendor },
        { label: "Custom client", mark: scoutCli },
        { label: "Worst case", mark: { ...longAgent, sponsor: alex } },
      ]}
    />
  ),
};

export const Muted: Story = {
  render: () => (
    <Samples
      rows={[
        { label: "Default", mark: tide },
        { label: "Stopped", mark: { ...tide, muted: true } },
      ]}
    />
  ),
};

export const ChineseName: Story = {
  render: () => (
    <AgentMark name={chineseSample.agent} sponsor={chineseSample.person} />
  ),
  async play({ canvas }) {
    await expect(
      canvas.getByText(chineseSample.person, { exact: true }),
    ).toBeVisible();
    await expect(
      canvas.getByText(chineseSample.initial, { exact: true }),
    ).toBeVisible();
  },
};

const scoutHeader: AgentMarkProps = {
  ...scout,
  variant: "header",
  tone: "tint-2",
  sponsor: viewer,
  viewer,
  status: { state: "working" },
};

export const Header: Story = {
  render: () => (
    <Samples
      stacked={false}
      rows={[
        { label: "Full", mark: fullHeader },
        {
          label: "Idle 3 d",
          mark: {
            ...tide,
            harness: harbor.harness,
            variant: "header",
            sponsor: viewer,
            viewer,
            status: { state: "idle", since: "3 d" },
          },
        },
        { label: "Vendor missing", mark: scoutHeader },
        {
          label: "Custom client",
          mark: { ...scoutHeader, harness: scoutCli.harness },
        },
        { label: "Worst case", mark: longHeader },
      ]}
    />
  ),
};

export const PickerOption: Story = {
  render: () => (
    <Listbox
      aria-label="Assign to"
      activation="manual"
      defaultValue="dana"
      className={styles.picker}
    >
      <ListboxGroup className={styles.group}>
        <ListboxGroupLabel className={styles.groupLabel}>
          People
        </ListboxGroupLabel>
        {pickerPeople.map(({ id, name, initial, role }) => (
          <ListboxItem
            key={id}
            value={id}
            label={name}
            className={cx(styles.option, styles.personOption)}
          >
            <Avatar size="sm" aria-hidden="true">
              <AvatarFallback>{initial}</AvatarFallback>
            </Avatar>
            <span className={styles.personName}>{name}</span>
            <span className={styles.role}>
              {name === viewer ? "You" : role}
            </span>
          </ListboxItem>
        ))}
      </ListboxGroup>
      <ListboxSeparator className={styles.separator} />
      <ListboxGroup className={styles.group}>
        <ListboxGroupLabel className={styles.groupLabel}>
          Agents
        </ListboxGroupLabel>
        <ListboxItem
          value="harbor"
          label={harbor.name}
          className={styles.option}
        >
          <AgentMark {...harbor} variant="picker" />
        </ListboxItem>
        <ListboxItem value="tide" label={tide.name} className={styles.option}>
          <AgentMark {...tide} harness={harbor.harness} variant="picker" />
        </ListboxItem>
        <ListboxItem value="scout" label={scout.name} className={styles.option}>
          <AgentMark {...scout} variant="picker" />
        </ListboxItem>
        <ListboxItem
          value="reconciliation"
          label={longName}
          className={styles.option}
        >
          <AgentMark name={longName} tone="tint-2" variant="picker" />
        </ListboxItem>
      </ListboxGroup>
    </Listbox>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
  render: () => (
    <PhoneStoryShell tab="Spaces">
      <div className={styles.phone}>
        <Tray>
          <TrayHeader icon={Bot} heading={<h3>Agents</h3>} />
          <Card>
            <ul className={styles.phoneList}>
              {[larkSponsored, tide, longAgent, scout].map((mark) => (
                <li className={styles.row} key={mark.name}>
                  <AgentMark {...mark} />
                </li>
              ))}
            </ul>
          </Card>
        </Tray>
        <Tray>
          <TrayHeader icon={Bot} heading={<h3>Agent page</h3>} />
          <Card>
            <AgentMark {...fullHeader} stacked />
          </Card>
        </Tray>
      </div>
    </PhoneStoryShell>
  ),
};

export const WorstCase: Story = {
  render: () => (
    <Samples
      rows={[
        { label: "Inline", mark: { ...longAgent, sponsor: alex } },
        { label: "Header", mark: longHeader },
      ]}
    />
  ),
};

export const PlainOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <Samples
      rows={[
        { label: "Agent", mark: { ...lark, variant: "plain" } },
        {
          label: "Muted agent",
          mark: {
            ...harbor,
            name: `${harbor.name} · ${world.worstCase.longNonLatinName}`,
            variant: "plain",
            description: "Claude",
            nested: true,
          },
        },
      ]}
    />
  ),
};
