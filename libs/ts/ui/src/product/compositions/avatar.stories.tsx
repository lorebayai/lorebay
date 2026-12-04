import { scenarioPeople } from "../story-data/scenario-cast";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { Layers, Users, Wrench } from "lucide-react";
import {
  Avatar,
  AvatarFallback,
  AvatarStack,
  type AvatarProps,
  type AvatarStackPerson,
} from "../../primitives/avatar";
import intrinsic from "../../primitives/avatar/avatar-stories.module.css";
import { Card } from "../../primitives/card";
import { Tile } from "../../primitives/tile";
import { Tray, TrayHeader } from "../../primitives/tray";
import { AgentMark } from "../shared/agent-mark";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { agent, member, space, world } from "../story-data/world";
import styles from "./avatar-stories.module.css";

const meta = {
  title: "Product/Compositions/Avatar",
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

function castMember(id: string) {
  const record = member(id);
  if (!record)
    throw new Error("The avatar roster requires a sample membership.");
  return record;
}

const elena = castMember("elena");
const miles = castMember("miles");
const { remy } = scenarioPeople;
const harbor = agent("Harbor");
const ops = space("research");
const sizes = [
  ["xs", 20],
  ["sm", 24],
  ["md", 32],
  ["lg", 48],
] as const;
const opsPeople: AvatarStackPerson[] = world.members.map(({ id }) => {
  const { name, initial } = castMember(id);
  return {
    id,
    name,
    initials: initial,
    detail: id === elena.id ? "You" : undefined,
  };
});

function Face({
  initial,
  size,
  variant,
}: {
  initial: string;
  size?: AvatarProps["size"];
  variant?: AvatarProps["variant"];
}) {
  return (
    <Avatar aria-hidden="true" size={size} variant={variant}>
      <AvatarFallback>{initial}</AvatarFallback>
    </Avatar>
  );
}

function PersonRow({
  name,
  initial,
  line,
  variant,
  viewer,
}: {
  name: string;
  initial: string;
  line: string;
  variant?: AvatarProps["variant"];
  viewer?: boolean;
}) {
  return (
    <li>
      <Face initial={initial} variant={variant} />
      <span className={intrinsic.memberName}>
        <b>
          {name}
          {viewer && (
            <>
              {" "}
              <span>(you)</span>
            </>
          )}
        </b>
        <small>{line}</small>
      </span>
    </li>
  );
}

export const Roster: Story = {
  render: () => (
    <div className={styles.roster}>
      <Card className={styles.sizesCard}>
        <div
          className={intrinsic.sizes}
          role="img"
          aria-label="Elena’s face and Remy’s hollow face at sizes xs, sm, md and lg"
        >
          <span aria-hidden="true">{elena.name}</span>
          {sizes.map(([size]) => (
            <Face key={size} initial={elena.initial} size={size} />
          ))}
          <span aria-hidden="true">{remy.name}</span>
          {sizes.map(([size]) => (
            <Face
              key={size}
              initial={remy.initial}
              size={size}
              variant="hollow"
            />
          ))}
          <span aria-hidden="true" />
          {sizes.map(([size, diameter]) => (
            <small key={size} aria-hidden="true">
              {size} · {diameter}
            </small>
          ))}
        </div>
      </Card>
      <Card className={styles.peopleCard}>
        <ul className={intrinsic.members} role="list" aria-label="Members">
          <PersonRow {...elena} line={elena.role} viewer />
          <PersonRow {...miles} line={miles.role} />
        </ul>
        <div className={styles.agent}>
          <AgentMark name="Harbor" tone="tint-3" harness={harbor?.harness} />
          <small>Agents never get a face</small>
        </div>
      </Card>
    </div>
  ),
};

export const Members: Story = {
  render: () => (
    <Tray className={styles.tray}>
      <TrayHeader icon={Users} heading={<h2>Members</h2>} />
      <Card size="tight">
        <ul className={intrinsic.members} role="list">
          <PersonRow {...elena} line={elena.role} viewer />
          <PersonRow {...miles} line={miles.role} variant="pale" />
        </ul>
      </Card>
    </Tray>
  ),
};

const peopleCount = `${String(opsPeople.length)} people`;
const stackLabel = `${peopleCount} in Ops`;

export const OpenStack: Story = {
  render: () => (
    <div className={styles.desktop}>
      <Tray className={styles.tray}>
        <TrayHeader icon={Layers} heading={<h2>Your spaces</h2>} />
        <Card size="tight" className={styles.spaceRow}>
          <Tile icon={Wrench} tone="tint-1" />
          <span className={intrinsic.memberName}>
            <b>{ops?.name}</b>
            <small>
              {peopleCount} · {ops?.agents} agents
            </small>
          </span>
          <AvatarStack
            people={opsPeople}
            label={stackLabel}
            presentation="popover"
            defaultOpen
          />
        </Card>
      </Tray>
    </div>
  ),
};

function PhoneMembers({ open = false }: { open?: boolean }) {
  return (
    <PhoneStoryShell space="research">
      <Tray>
        <TrayHeader icon={Users} heading={<h2>People</h2>} />
        <Card size="tight" className={styles.phoneCard}>
          <AvatarStack
            people={opsPeople}
            label={stackLabel}
            summary={peopleCount}
            presentation="sheet"
            defaultOpen={open}
          />
          <ul className={intrinsic.members} role="list">
            <PersonRow {...elena} line={elena.role} viewer />
            <PersonRow {...miles} line={miles.role} />
          </ul>
        </Card>
      </Tray>
    </PhoneStoryShell>
  );
}

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => <PhoneMembers />,
};

export const OpenOnPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => <PhoneMembers open />,
};
