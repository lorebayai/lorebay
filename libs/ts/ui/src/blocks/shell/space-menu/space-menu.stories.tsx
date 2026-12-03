import type { Meta, StoryObj } from "@storybook/react-vite";
import { Layers, Tag, Wrench } from "lucide-react";
import { AppShellScopeSwitcher, type AppShellScope } from "../app-shell";
import styles from "./space-menu.stories.module.css";
import {
  SpaceMenu,
  SpaceMenuFoot,
  type SpaceMenuFootProps,
  type SpaceMenuProps,
} from ".";

const crew = {
  id: "crew",
  label: "Crew launch",
  icon: Tag,
  tone: "tint-2",
  count: 2,
} satisfies AppShellScope;
const scopes: AppShellScope[] = [
  crew,
  { id: "ops", label: "Ops & support", icon: Wrench, tone: "tint-3", count: 1 },
  { id: "research", label: "Customer research", icon: Layers, tone: "tint-1" },
];

function Example({
  lead,
  ...props
}: SpaceMenuProps & Pick<SpaceMenuFootProps, "lead">) {
  if (!props.phone)
    return (
      <div className={styles.sidebar}>
        <AppShellScopeSwitcher
          current={crew}
          scopes={scopes}
          label={`${crew.label}: switch space`}
          parentLabel="Rowanfield"
          groupLabel="Your spaces"
          allLabel="All spaces"
          createLabel="Create a space"
          onSelect={() => undefined}
          onAll={() => undefined}
          onArrange={() => undefined}
        />
        <SpaceMenu {...props} />
      </div>
    );
  return (
    <div className={styles.phone}>
      <AppShellScopeSwitcher
        compact
        defaultOpen
        current={crew}
        scopes={scopes.map((scope) => ({
          ...scope,
          pinned: scope.id === "crew",
        }))}
        label={`${crew.label}: switch space`}
        parentLabel="Rowanfield"
        groupLabel="Your spaces"
        allLabel="All spaces"
        createLabel="Create a space"
        onCreate={() => undefined}
        onSelect={() => undefined}
        onAll={() => undefined}
        onArrange={() => undefined}
        currentSpaceMenu={<SpaceMenu {...props} />}
        currentSpaceFoot={<SpaceMenuFoot onLeave={props.onLeave} lead={lead} />}
      />
    </div>
  );
}

const meta = {
  title: "Blocks/Shell/SpaceMenu",
  component: Example,
  args: {
    spaceName: crew.label,
    peopleCount: 9,
    agentCount: 9,
    lead: true,
    phone: false,
    onOpenMembers: () => undefined,
    onOpenJoinPrompt: () => undefined,
    onLeave: () => undefined,
  },
} satisfies Meta<typeof Example>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Lead: Story = {};

export const Singular: Story = { args: { peopleCount: 1, agentCount: 1 } };

export const WithoutLeave: Story = { args: { onLeave: undefined } };

export const LargeCounts: Story = {
  args: { peopleCount: 1204, agentCount: 87 },
};

export const SpaceActionsOpen: Story = {
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Space actions" }),
    );
  },
};

export const SwitcherOpen: Story = {
  play: async ({ canvas, userEvent }) => {
    const trigger = canvas
      .getAllByRole("button")
      .find((node) =>
        node.getAttribute("aria-description")?.endsWith("switch space"),
      );
    if (trigger) await userEvent.click(trigger);
  },
};

export const OpenOnPhone: Story = {
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OpenOnPhoneContributor: Story = {
  args: { phone: true, lead: false },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OpenOnPhoneLargeCounts: Story = {
  args: { phone: true, peopleCount: 1204, agentCount: 87 },
  globals: { viewport: { value: "phone", isRotated: false } },
};
