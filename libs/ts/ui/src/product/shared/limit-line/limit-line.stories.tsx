"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronDown,
  House,
  Inbox,
  Layers,
  Newspaper,
  Search,
  UserRound,
} from "lucide-react";
import { useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Badge } from "../../../primitives/badge";
import { Card } from "../../../primitives/card";
import { SlotPlaceholder } from "../../../primitives/slot-placeholder";
import { Tile } from "../../../primitives/tile";
import { Tray } from "../../../primitives/tray";
import { space, world } from "../../story-data/world";
import { LimitLine } from "./limit-line";
import { LimitMeter } from "./limit-meter";
import styles from "./limit-line.stories.module.css";

const ops = space("ops");
if (!ops)
  throw new Error("The role limit story needs a space that sets the role.");
const opsName = ops.name.split(" & ", 1)[0] ?? ops.name;
const rowanfield = world.org.name;
const noActionDescription = `Your agents can only read in ${rowanfield}`;

const meta = {
  title: "Product/Shared/LimitLine",
  component: LimitLine,
  args: { description: noActionDescription, consequence: "" },
  parameters: { layout: "centered" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

function SpaceRoleLine() {
  const [asked, setAsked] = useState(false);
  return (
    <LimitLine
      description={`Viewer in ${opsName} · set by ${opsName}`}
      consequence="You can read here. Changing anything needs Contributor access."
      action={
        asked
          ? { confirmation: `Asked ${opsName}' leads · just now` }
          : {
              label: "Ask for Contributor",
              onClick: () => {
                setAsked(true);
              },
            }
      }
    />
  );
}

function ServerCountLine() {
  return (
    <LimitLine
      figure={`${String(world.totals.spaces)} of 3 spaces`}
      description={`${rowanfield}'s space limit · set by ${rowanfield}`}
      consequence="A new space waits until the limit rises."
      end={<SlotPlaceholder name="limitLineEnd" />}
    />
  );
}

function Example({
  children,
  meter,
}: {
  children: ReactNode;
  meter?: boolean;
}) {
  return (
    <div className={styles.example}>
      <Tray className={styles.tray}>
        <Card className={meter ? styles.usage : undefined} data-specimen="">
          {children}
        </Card>
      </Tray>
    </div>
  );
}

export const SpaceRoleLimit: Story = {
  render: () => (
    <Example>
      <SpaceRoleLine />
    </Example>
  ),
};

export const ServerCountLimit: Story = {
  render: () => (
    <Example>
      <ServerCountLine />
    </Example>
  ),
};

export const StorageMeter: Story = {
  render: () => (
    <Example meter>
      <LimitMeter
        label="Storage"
        used={412}
        limit={world.storage.limitGb}
        reading={`412 of ${String(world.storage.limitGb)} GB`}
        legend="At the limit, agents can't store new files. Links still work, and everything stays viewable."
      >
        <LimitLine
          description={`${rowanfield}'s storage limit · set by ${rowanfield}`}
          consequence=""
          end={<SlotPlaceholder name="limitLineEnd" />}
        />
      </LimitMeter>
    </Example>
  ),
};

export const NoAction: Story = {
  render: (args) => (
    <Example>
      <LimitLine {...args} />
    </Example>
  ),
};

const navigation = [
  { label: "Home", icon: House },
  { label: "Inbox", icon: Inbox },
  { label: "Feed", icon: Newspaper },
  { label: "Spaces", icon: Layers },
  { label: "Me", icon: UserRound },
];

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.phone} data-phone="">
      <header className={styles.phoneHeader}>
        <Tile letter={world.org.initial} tone="inverse" size="phone" />
        <strong>{rowanfield}</strong>
        <Icon icon={ChevronDown} className={styles.phoneChevron} />
        <Icon icon={Search} className={styles.phoneSearch} />
      </header>
      <main className={styles.phoneMain}>
        <h1>My agents</h1>
        <Tray className={styles.tray}>
          <Card>
            <SpaceRoleLine />
          </Card>
        </Tray>
        <Tray className={styles.tray}>
          <Card>
            <ServerCountLine />
          </Card>
        </Tray>
      </main>
      <footer className={styles.phoneNavigation}>
        {navigation.map(({ label, icon }) => (
          <span key={label} aria-current={label === "Me" ? "page" : undefined}>
            <Icon icon={icon} />
            {label}
            {label === "Inbox" && (
              <Badge className={styles.inboxCount} count={3} size="sm" />
            )}
          </span>
        ))}
      </footer>
    </div>
  ),
};
