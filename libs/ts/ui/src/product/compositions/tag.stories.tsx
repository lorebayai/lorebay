import { longOrganization, scenarioPeople } from "../story-data/scenario-cast";
import { launchEmail } from "../story-data/work-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { Check, Lock, Users } from "lucide-react";
import { type ReactNode, useId } from "react";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Card } from "../../primitives/card";
import { Tag } from "../../primitives/tag";
import styles from "../../primitives/tag/tag-stories.module.css";
import { Tile } from "../../primitives/tile";
import { Tray, TrayHeader } from "../../primitives/tray";
import { cx } from "../../styles/cx";
import { HarnessLogo } from "../agents/harness-logo";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { member, world } from "../story-data/world";

const meta = {
  title: "Product/Compositions/Tag",
} satisfies Meta<typeof Tag>;

export default meta;
type Story = StoryObj<typeof meta>;

const quill = world.agents.find(({ id }) => id === "quill");
if (!quill) throw new Error("The tag examples require a sample agent.");
const { name: agentName, harness: agentHarness } = quill;
const worst = {
  person: scenarioPeople.maximiliana.name,
  org: longOrganization.name,
  flag: "1,284 members in 99 spaces across 12 regional teams",
  member: {
    name: scenarioPeople.maria.name,
    role: "Member",
  },
};

const alex = member("alex");
if (!alex) throw new Error("The member example needs a sample admin.");
const { name: alexName, initial: alexInitial, role: alexRole } = alex;
const members = [alex, { name: scenarioPeople.noor.name, role: "Member" }];

function Face({ initial }: { initial: string }) {
  return (
    <Avatar aria-hidden="true">
      <AvatarFallback>{initial}</AvatarFallback>
    </Avatar>
  );
}

function Row({
  mark,
  name,
  flags,
}: {
  mark: ReactNode;
  name: ReactNode;
  flags: ReactNode;
}) {
  return (
    <li>
      {mark}
      <span className={styles.name}>{name}</span>
      <span className={styles.tags}>{flags}</span>
    </li>
  );
}

function FlagRows({ long, phone }: { long: boolean; phone?: boolean }) {
  const you = (
    <Row
      mark={<Face initial={world.me.initial} />}
      name={
        <>
          <span>{long ? worst.person : world.me.name}</span>
          <span className={styles.you}>(you)</span>
        </>
      }
      flags={<Tag>Member</Tag>}
    />
  );
  const org = (
    <Row
      mark={
        <Tile
          letter={world.org.initial}
          tone="inverse"
          variant="label"
          className={styles.rowTile}
        />
      }
      name={<span>{long ? worst.org : world.org.name}</span>}
      flags={
        <Tag className={styles.plan}>{long ? worst.flag : "18 members"}</Tag>
      }
    />
  );
  const agent = (
    <Row
      mark={<Tile letter={agentName.charAt(0)} className={styles.rowTile} />}
      name={
        <>
          <span>{agentName}</span>
          <HarnessLogo harness={agentHarness} namedBy={agentName} />
        </>
      }
      flags={<Tag icon={Lock}>reads only</Tag>}
    />
  );

  return (
    <ul className={styles.rows} role="list">
      {phone ? org : you}
      {phone ? you : org}
      {phone && (
        <Row
          mark={<Face initial={alexInitial} />}
          name={<span>{alexName}</span>}
          flags={<Tag>{alexRole}</Tag>}
        />
      )}
      {agent}
      {!phone && (
        <Row
          mark={
            <Tile
              icon={Check}
              className={cx(styles.rowTile, styles.taskMark)}
            />
          }
          name={
            <span>
              <span className={styles.key}>{launchEmail.key}</span>{" "}
              {launchEmail.title}
            </span>
          }
          flags={<Tag>Sample</Tag>}
        />
      )}
    </ul>
  );
}

function BoxedExample({ long = false }: { long?: boolean }) {
  return (
    <div className={styles.stage}>
      <div className={styles.example}>
        <p className={styles.caption}>The set</p>
        <div className={styles.set}>
          <Tag>Admin</Tag>
          <Tag>Private</Tag>
          <Tag>Sample</Tag>
          <Tag icon={Lock}>reads only</Tag>
          <Tag>Owner</Tag>
        </div>
      </div>
      <div className={styles.example}>
        <p className={styles.caption}>
          Beside a name; a long one stops at 160px and shows in full on hover,
          focus or tap
        </p>
        <Card size="tight" className={styles.card}>
          <FlagRows long={long} />
        </Card>
      </div>
    </div>
  );
}

function MembersTray({ children }: { children: ReactNode }) {
  const title = useId();
  return (
    <Tray className={styles.tray} aria-labelledby={title}>
      <TrayHeader icon={Users} heading={<h2 id={title}>Members</h2>} />
      <Card size="tight" className={styles.card}>
        {children}
      </Card>
    </Tray>
  );
}

function PlainExample({
  long = false,
  wide = false,
}: {
  long?: boolean;
  wide?: boolean;
}) {
  const people = long ? [worst.member, ...members.slice(1)] : members;
  return (
    <div className={cx(styles.stage, wide && styles.wide)}>
      <MembersTray>
        <ul className={cx(styles.rows, styles.roles)} role="list">
          {people.map(({ name, role }) => (
            <li key={name}>
              <Face initial={name.charAt(0)} />
              <span className={styles.person}>
                <strong>{name}</strong>
              </span>
              <Tag variant="plain" className={styles.role}>
                {role}
              </Tag>
            </li>
          ))}
        </ul>
      </MembersTray>
    </div>
  );
}

function PhoneExample({ long = false }: { long?: boolean }) {
  return (
    <PhoneStoryShell tab="Me" push={{ back: "Settings", title: "Members" }}>
      <div className={styles.phone}>
        <MembersTray>
          <FlagRows long={long} phone />
        </MembersTray>
      </div>
    </PhoneStoryShell>
  );
}

export const BoxedBesideNames: Story = { render: () => <BoxedExample /> };
export const PlainRole: Story = { render: () => <PlainExample /> };
export const PlainRoleColumn: Story = { render: () => <PlainExample wide /> };
export const LongFlag: Story = { render: () => <BoxedExample long /> };
export const LongMember: Story = { render: () => <PlainExample long /> };
export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <PhoneExample />,
};
export const LongFlagOnPhone: Story = {
  ...OnPhone,
  render: () => <PhoneExample long />,
};
export const OpenLongFlagOnPhone: Story = {
  ...LongFlagOnPhone,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      await canvas.findByRole("button", { name: worst.flag }),
    );
  },
};
