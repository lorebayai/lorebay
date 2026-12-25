import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronLeft,
  ChevronRight,
  Coins,
  Folder,
  House,
  Inbox,
  Layers,
  Newspaper,
  Tag,
  Target,
  UserRound,
  Wrench,
} from "lucide-react";
import { useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Badge } from "../../primitives/badge";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Tile, type TileProps } from "../../primitives/tile";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { Tray, TrayHeader } from "../../primitives/tray";
import { Breadcrumb } from "../breadcrumb";
import {
  SortableList,
  SortableMoveList,
  type SortableListEntry,
  type SortableListItem,
} from "./sortable-list";
import styles from "./sortable-list-stories.module.css";

const meta = {
  title: "Patterns/SortableList",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const zones = [
  { id: "pinned", label: "Pinned", emptyLabel: "Drag a space here to pin it" },
  {
    id: "spaces",
    label: "Spaces",
    emptyLabel: "Drag a space here to unpin it",
  },
];

const spaces = [
  {
    id: "research",
    label: "Customer research",
    icon: Wrench,
    tone: "tint-1",
    count: 4,
  },
  { id: "ops", label: "Ops & support", icon: Coins, tone: "tint-2", count: 2 },
  {
    id: "crew",
    label: "Crew launch",
    icon: Tag,
    tone: "tint-3",
    count: 2,
  },
] satisfies {
  id: string;
  label: string;
  icon: TileProps["icon"];
  tone: TileProps["tone"];
  count: number;
}[];

const widgets = [
  { id: "waiting", label: "Waiting on you", icon: Inbox },
  { id: "goals", label: "Goals", icon: Target },
  { id: "feed", label: "Feed", icon: Newspaper },
  { id: "spend", label: "Spend", icon: Coins },
  { id: "files", label: "Files", icon: Folder },
].map(({ id, label, icon }) => ({ id, label, leading: <Icon icon={icon} /> }));

const tabs = [
  { label: "Home", icon: House },
  { label: "Inbox", icon: Inbox },
  { label: "Feed", icon: Newspaper },
  { label: "Spaces", icon: Layers },
  { label: "Me", icon: UserRound },
];

function Phone({
  title,
  back,
  children,
}: {
  title: string;
  back: "Home" | "Spaces";
  children: ReactNode;
}) {
  return (
    <div className={styles.phone} data-preview-phone="">
      <div className={styles.phoneBar}>
        <span className={styles.back} aria-hidden="true">
          <Icon icon={ChevronLeft} />
          {back}
        </span>
        <strong>{title}</strong>
      </div>
      <div className={styles.phoneBody}>{children}</div>
      <div className={styles.tabs} aria-hidden="true">
        {tabs.map(({ label, icon }) => (
          <span
            className={styles.tab}
            key={label}
            data-current={label === back || undefined}
          >
            <Icon icon={icon} size="md" />
            {label}
            {label === "Inbox" && (
              <Badge count={3} size="sm" placement="phone" />
            )}
          </span>
        ))}
      </div>
    </div>
  );
}

function SpacesExample({
  phone = false,
  long = false,
}: {
  phone?: boolean;
  long?: boolean;
}) {
  const [items, setItems] = useState<SortableListEntry[]>(() =>
    spaces.map(({ id, label, icon, tone, count }, index) => ({
      id,
      label:
        long && index === 0
          ? "Sammlungsverwaltung für unternehmensweite Betriebsplanung — Müller GmbH"
          : label,
      zone: index === 0 && !long ? "pinned" : "spaces",
      leading: <Tile icon={icon} tone={tone} />,
      trailing: (
        <>
          <Badge count={long && index === 0 ? 120 : count} aria-hidden="true" />
          <VisuallyHidden>{`${String(long && index === 0 ? 120 : count)} waiting on you`}</VisuallyHidden>
        </>
      ),
    })),
  );

  const list = (
    <SortableList
      label="Spaces"
      zones={zones}
      items={items}
      onReorder={setItems}
      savedMessage="Order saved for every device"
      zoneChangeMessage={(zone) =>
        zone === "pinned" ? "Pinned." : "Unpinned."
      }
    />
  );

  return (
    <div className={styles.example}>
      {phone ? (
        <Phone title="Order spaces" back="Spaces">
          {list}
        </Phone>
      ) : (
        <Tray className={styles.rail}>
          <TrayHeader icon={Layers} heading={<h2>Spaces</h2>} />
          <Card size="tight">{list}</Card>
        </Tray>
      )}
    </div>
  );
}

function MoveExample({ phone = false }: { phone?: boolean }) {
  const [items, setItems] = useState<SortableListItem[]>(widgets);
  const list = (
    <SortableMoveList
      label="Home widgets"
      items={items}
      onReorder={setItems}
      savedMessage="Layout saved for every device"
      header={(save) => (
        <div className={styles.editHeader}>
          {phone ? (
            <h2>Edit layout</h2>
          ) : (
            <>
              <Breadcrumb
                className={styles.wideCrumb}
                ancestors={[{ label: "Home", href: "#home" }]}
                current="Edit layout"
              />
              <nav className={styles.compactCrumb} aria-label="Breadcrumb">
                <a href="#home">Home</a>
                <Icon icon={ChevronRight} />
                <span aria-current="page">Edit layout</span>
              </nav>
            </>
          )}
          <Button variant="primary" size="sm" onClick={save}>
            Done
          </Button>
        </div>
      )}
    />
  );

  return (
    <div className={styles.example}>
      {phone ? (
        <Phone title="Edit layout" back="Home">
          {list}
        </Phone>
      ) : (
        <div className={styles.pane}>{list}</div>
      )}
    </div>
  );
}

const phone = { viewport: { value: "phone", isRotated: false } };

export const GripDragAndKeys: Story = { render: () => <SpacesExample /> };

export const Dragging: Story = {
  render: () => <SpacesExample />,
  play: ({ canvas }) => {
    const grip = canvas.getByRole("button", {
      name: "Reorder \u2068Ops & support\u2069",
    });
    const bounds = grip.getBoundingClientRect();
    const pointer = {
      pointerId: 1,
      pointerType: "mouse",
      isPrimary: true,
      buttons: 1,
      button: 0,
      bubbles: true,
      clientX: bounds.x + bounds.width / 2,
      clientY: bounds.y + bounds.height / 2,
    };
    grip.dispatchEvent(new PointerEvent("pointerdown", pointer));
    grip.dispatchEvent(
      new PointerEvent("pointermove", {
        ...pointer,
        clientY: pointer.clientY - 48,
      }),
    );
  },
};

export const Keyboard: Story = {
  render: () => <SpacesExample />,
  play: async ({ canvas, userEvent }) => {
    canvas
      .getByRole("button", { name: "Reorder \u2068Crew launch\u2069" })
      .focus();
    await userEvent.keyboard(" [ArrowUp]");
  },
};

export const Saved: Story = {
  render: () => <SpacesExample />,
  play: async ({ canvas, userEvent }) => {
    const grip = canvas.getByRole("button", {
      name: "Reorder \u2068Crew launch\u2069",
    });
    grip.focus();
    await userEvent.keyboard(" [ArrowUp] ");
    grip.blur();
  },
};

export const GripOnPhone: Story = {
  render: () => <SpacesExample phone />,
  globals: phone,
};

export const MoveButtons: Story = { render: () => <MoveExample /> };

export const MoveButtonsOnPhone: Story = {
  render: () => <MoveExample phone />,
  globals: phone,
};

export const MoveMenu: Story = {
  render: () => <MoveExample />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Move \u2068Waiting on you\u2069" }),
    );
  },
};

export const LayoutSaved: Story = {
  render: () => <MoveExample />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Done" }));
  },
};

export const LongContent: Story = {
  render: () => <SpacesExample phone long />,
  globals: phone,
};
