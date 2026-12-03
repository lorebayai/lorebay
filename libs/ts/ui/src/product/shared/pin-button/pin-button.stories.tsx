import type { Meta, StoryObj } from "@storybook/react-vite";
import { BookOpen } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Card } from "../../../primitives/card";
import { Notice } from "../../../primitives/notice";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { person, space, world } from "../../story-data/world";
import {
  PinButton,
  PinMoreSheet,
  PinTargetMenu,
  PinnedList,
  PinUndoRegion,
  type PinnedItem,
  type PinTarget,
  type PinTargetMenuProps,
} from "./index";
import styles from "./pin-button-stories.module.css";

const meta = {
  title: "Product/Shared/PinButton",
  component: PinButton,
} satisfies Meta<typeof PinButton>;

export default meta;
type Story = StoryObj;

function fixture<T>(record: T | undefined): T {
  if (record === undefined)
    throw new Error(
      "A pin needs the shared item and context a reader recognizes.",
    );
  return record;
}

const refund = fixture(
  world.knowledge.find(({ title }) => title === "Refund policy"),
);
const hiring = fixture(world.goals.find(({ key }) => key === "G-3"));
const batch = fixture(world.tasks.find(({ key }) => key === "T-41"));
const ops = fixture(space("research"));
const miles = fixture(person("miles"));
const pinTarget = `${ops.name} Overview`;
const milesFirst = fixture(miles.name.split(" ")[0]);
const targets = [
  { id: "home", label: "Home", pinned: true },
  { id: ops.id, label: pinTarget, pinned: false },
] as const satisfies readonly PinTarget[];
const pins = [
  {
    id: "refund-policy",
    name: refund.title,
    kind: "Knowledge",
    space: ops.name,
    pinnedBy: milesFirst,
    pinned: true,
  },
  {
    id: hiring.key,
    name: hiring.name,
    kind: "Goal",
    space: ops.name,
    pinnedBy: "you",
    pinned: true,
  },
  {
    id: batch.key,
    name: batch.title,
    kind: "Task",
    space: ops.name,
    pinnedBy: world.me.first,
    pinned: true,
  },
] as const satisfies readonly PinnedItem[];

function Stage({ children }: { children: ReactNode }) {
  return (
    <div className={styles.stage}>
      <PinUndoRegion>{children}</PinUndoRegion>
    </div>
  );
}

function ExampleRow({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <div className={styles.row}>
      <span className={styles.label}>{label}</span>
      {children}
    </div>
  );
}

function ToggleExample({
  initialPinned = false,
  attribution = refund.title,
  disabled,
  pending,
}: {
  initialPinned?: boolean;
  attribution?: string;
  disabled?: boolean;
  pending?: boolean;
}) {
  const [pinned, setPinned] = useState(initialPinned);
  return (
    <PinButton
      objectName={refund.title}
      pinned={pinned}
      onPinnedChange={setPinned}
      attribution={attribution}
      disabled={disabled}
      pending={pending}
    />
  );
}

export const WordToggle: Story = {
  render: () => (
    <Stage>
      <ExampleRow label="Pin">
        <ToggleExample />
      </ExampleRow>
      <ExampleRow label="Pinned">
        <ToggleExample initialPinned />
      </ExampleRow>
      <ExampleRow label={`Pinned by ${milesFirst}`}>
        <ToggleExample
          initialPinned
          attribution={`${miles.name} pinned this to ${pinTarget}`}
        />
      </ExampleRow>
      <ExampleRow label="Viewer">
        <PinButton viewer attribution={`Pinned to Home by ${milesFirst}`} />
      </ExampleRow>
    </Stage>
  ),
};

export const Unavailable: Story = {
  render: () => (
    <Stage>
      <ExampleRow label="Disabled">
        <ToggleExample disabled />
      </ExampleRow>
      <ExampleRow label="Pending">
        <ToggleExample pending />
      </ExampleRow>
    </Stage>
  ),
};

function TargetExample({
  phone = false,
  objectName = refund.title,
  initialTargets = targets,
  fullHome = false,
}: {
  phone?: boolean;
  objectName?: string;
  initialTargets?: readonly PinTarget[];
  fullHome?: boolean;
}) {
  const [state, setState] = useState(initialTargets);
  const [declined, setDeclined] = useState(false);
  const targetProps = {
    objectName,
    targets: state,
    defaultOpen: true,
    onTargetChange: (id, pinned) => {
      if (fullHome && id === "home" && pinned) {
        setDeclined(true);
        return false;
      }
      setDeclined(false);
      setState((current) =>
        current.map((target) =>
          target.id === id ? { ...target, pinned } : target,
        ),
      );
    },
  } satisfies PinTargetMenuProps;

  return phone ? (
    <PinMoreSheet {...targetProps}>
      {(trigger) => (
        <Tray aria-label={objectName}>
          <TrayHeader
            icon={BookOpen}
            heading={<h2>{objectName}</h2>}
            actions={trigger}
          />
          <Card size="tight">
            <p className={styles.phoneContext}>
              {refund.by}, {refund.updated} ago. {refund.state}.
            </p>
          </Card>
        </Tray>
      )}
    </PinMoreSheet>
  ) : (
    <>
      <PinTargetMenu {...targetProps} />
      {declined && (
        <Notice role="status">
          Home holds up to 100 pins. Unpin one to pin another.
        </Notice>
      )}
    </>
  );
}

export const TwoTargetMenu: Story = {
  render: () => (
    <Stage>
      <TargetExample />
    </Stage>
  ),
};

export const DeclinedTarget: Story = {
  render: () => (
    <Stage>
      <TargetExample
        fullHome
        initialTargets={[
          { ...targets[0], pinned: false },
          { ...targets[1], pinned: true },
        ]}
      />
    </Stage>
  ),
};

function ListExample({
  initialItems,
}: {
  initialItems: readonly PinnedItem[];
}) {
  const [items, setItems] = useState(initialItems);
  return (
    <PinnedList
      items={items}
      onPinnedChange={(id, pinned) => {
        setItems((current) =>
          current.map((item) => (item.id === id ? { ...item, pinned } : item)),
        );
      }}
    />
  );
}

export const PinnedHeader: Story = {
  render: () => (
    <Stage>
      <ListExample initialItems={pins} />
    </Stage>
  ),
};

export const EmptyPinned: Story = {
  render: () => (
    <Stage>
      <ListExample initialItems={[]} />
    </Stage>
  ),
};

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
  render: () => (
    <PhoneStoryShell space="research" section="Knowledge">
      <PinUndoRegion>
        <TargetExample phone />
      </PinUndoRegion>
    </PhoneStoryShell>
  ),
};

const longName =
  "Überweisung an Müller GmbH for North American operations and intake review";

export const WorstCase: Story = {
  render: () => (
    <Stage>
      <ListExample
        initialItems={[{ ...pins[0], name: longName }, ...pins.slice(1)]}
      />
      <TargetExample
        objectName={longName}
        initialTargets={[
          targets[0],
          { ...targets[1], label: `${longName} Overview` },
        ]}
      />
    </Stage>
  ),
};
