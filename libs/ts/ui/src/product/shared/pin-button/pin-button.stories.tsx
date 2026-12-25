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
  PinIconButton,
  PinMoreSheet,
  PinnedList,
  PinUndoRegion,
  readerPin,
  type PinIconButtonProps,
  type PinnedItem,
  type PinTarget,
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
const crew = fixture(space("crew"));
const ops = fixture(space("ops"));
const research = fixture(space("research"));
const miles = fixture(person("miles"));
const pinTarget = `${research.name} Overview`;
const milesFirst = fixture(miles.name.split(" ")[0]);
const targets = [
  { id: "home", label: "Home", pinned: true },
  { id: research.id, label: pinTarget, pinned: false },
] as const satisfies readonly PinTarget[];
const threeTargets = [crew, ops, research].map((item) => ({
  id: item.id,
  label: `${item.name} Overview`,
  pinned: true,
})) satisfies PinTarget[];
const viewerPin = fixture(
  readerPin(
    {
      objectName: refund.title,
      targets: [
        {
          id: "space",
          label: "Overview",
          pinned: true,
          pinnedBy: miles.name,
        },
      ],
    },
    false,
  ),
);
const pins = [
  {
    id: "refund-policy",
    name: refund.title,
    kind: "Knowledge",
    space: research.name,
    pinnedBy: milesFirst,
    pinned: true,
  },
  {
    id: hiring.key,
    name: hiring.name,
    kind: "Goal",
    space: research.name,
    pinnedBy: "you",
    pinned: true,
  },
  {
    id: batch.key,
    name: batch.title,
    kind: "Task",
    space: research.name,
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
  disabled,
  pending,
}: {
  initialPinned?: boolean;
  disabled?: boolean;
  pending?: boolean;
}) {
  const [pinned, setPinned] = useState(initialPinned);
  return (
    <PinButton
      objectName={refund.title}
      pinned={pinned}
      onPinnedChange={setPinned}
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
    </Stage>
  ),
};

export const IconToggle: Story = {
  render: () => (
    <Stage>
      <ExampleRow label="Not pinned">
        <TargetExample
          initialTargets={[{ id: "home", label: "Home", pinned: false }]}
        />
      </ExampleRow>
      <ExampleRow label="Pinned">
        <TargetExample
          initialTargets={[{ id: "home", label: "Home", pinned: true }]}
        />
      </ExampleRow>
      <ExampleRow label="Pinned to three">
        <TargetExample initialTargets={threeTargets} defaultOpen={false} />
      </ExampleRow>
      <ExampleRow label="Viewer">
        <PinIconButton {...viewerPin} />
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
  defaultOpen = true,
  fullHome = false,
}: {
  phone?: boolean;
  objectName?: string;
  initialTargets?: readonly PinTarget[];
  defaultOpen?: boolean;
  fullHome?: boolean;
}) {
  const [state, setState] = useState(initialTargets);
  const [declined, setDeclined] = useState(false);
  const targetProps = {
    objectName,
    targets: state,
    defaultOpen,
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
  } satisfies PinIconButtonProps;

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
      <PinIconButton {...targetProps} />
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

export const ThreeTargetMenu: Story = {
  render: () => (
    <Stage>
      <TargetExample
        initialTargets={threeTargets.map((target, index) =>
          index === 1 ? { ...target, pinnedBy: miles.name } : target,
        )}
      />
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
  phone,
}: {
  initialItems: readonly PinnedItem[];
  phone?: boolean;
}) {
  const [items, setItems] = useState(initialItems);
  return (
    <PinnedList
      phone={phone}
      items={items}
      onPinnedChange={(id, pinned) => {
        setItems((current) =>
          current.map((item) =>
            item.id === id
              ? { ...item, pinned, undoUntil: undefined, error: undefined }
              : item,
          ),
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

/** The pinned rows with the second one just unpinned, or refused its Undo. */
function secondUnpinned(state: Partial<PinnedItem>): PinnedItem[] {
  return pins.map((item, index) =>
    index === 1 ? { ...item, pinned: false, ...state } : item,
  );
}

function UndoExample({
  phone,
  refusal,
  failure,
}: {
  phone?: boolean;
  /** Shown on the row above the one just unpinned. */
  refusal?: string;
  /** Shown on the just unpinned row, after an Undo that can be tried again. */
  failure?: string;
}) {
  const [items] = useState(() =>
    secondUnpinned({ undoUntil: Date.now() + 10_000, error: failure }).map(
      (item, index) =>
        refusal && index === 0
          ? { ...item, pinned: false, error: refusal }
          : item,
    ),
  );
  return <ListExample initialItems={items} phone={phone} />;
}

const refused = `Only Owners and Admins of ${research.name} can pin.`;

export const UnpinnedWithUndo: Story = {
  name: "Unpinned, with Undo",
  render: () => (
    <div className={styles.stage}>
      <UndoExample />
    </div>
  ),
};

export const UndoFailed: Story = {
  name: "Undo failed",
  render: () => (
    <div className={styles.stage}>
      <UndoExample failure="Couldn’t pin it again. Try again." />
    </div>
  ),
};

export const UndoRefused: Story = {
  name: "Undo refused",
  render: () => (
    <div className={styles.stage}>
      <ListExample initialItems={secondUnpinned({ error: refused })} />
    </div>
  ),
};

export const UndoOnAPhone: Story = {
  name: "Unpinned, with Undo and a refusal · phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
  render: () => (
    <PhoneStoryShell space="research" section="Knowledge">
      <UndoExample phone refusal={refused} />
    </PhoneStoryShell>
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
        <TargetExample
          phone
          initialTargets={[
            { ...targets[0], pinned: false },
            { ...targets[1], pinned: true, pinnedBy: miles.name },
          ]}
        />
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
