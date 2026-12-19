import type { Meta, StoryObj } from "@storybook/react-vite";
import { Layers, Tag, Wrench } from "lucide-react";
import { expect, waitFor, within } from "storybook/test";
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
  onOpenSettings,
  ...props
}: SpaceMenuProps & Pick<SpaceMenuFootProps, "onOpenSettings">) {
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
        currentSpaceFoot={
          <SpaceMenuFoot
            onLeave={props.onLeave}
            onOpenSettings={onOpenSettings}
          />
        }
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
    phone: false,
    onOpenSettings: () => undefined,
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
  name: "Open on phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const settings = await page.findByRole("menuitem", { name: "Settings" });
    const leave = await page.findByRole("menuitem", { name: "Leave" });
    await waitFor(async () => {
      await expect(settings).toBeVisible();
      await expect(leave).toBeVisible();
    });
    await expect(
      Boolean(
        settings.compareDocumentPosition(leave) &
        Node.DOCUMENT_POSITION_FOLLOWING,
      ),
    ).toBe(true);
  },
};

export const OpenOnPhoneContributor: Story = {
  name: "Open on phone contributor",
  args: { phone: true, onOpenSettings: undefined },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("menuitem", { name: "Leave" }),
    ).toBeVisible();
    await expect(page.queryByRole("menuitem", { name: "Settings" })).toBeNull();
  },
};

export const OpenOnPhoneLargeCounts: Story = {
  args: { phone: true, peopleCount: 1204, agentCount: 87 },
  globals: { viewport: { value: "phone", isRotated: false } },
};
