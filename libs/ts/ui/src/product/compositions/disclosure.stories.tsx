import type { Meta, StoryObj } from "@storybook/react-vite";
import { Disclosure } from "../../primitives/disclosure";
import {
  DisclosureStage,
  PermissionsExample,
  SettingsExample,
} from "../../primitives/disclosure/disclosure.examples";
import { HarnessLogo } from "../agents/harness-logo";
import { AgentMark } from "../shared/agent-mark";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";

const meta = {
  title: "Product/Compositions/Disclosure",
  component: Disclosure,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof Disclosure>;
export default meta;
type Story = StoryObj<typeof meta>;

const ops =
  world.spaces.find(({ id }) => id === "research")?.name ?? "Customer research";
const harbor = world.agents.find(({ id }) => id === "harbor");
const name = harbor?.name ?? "Harbor";

export const SpaceSettings: Story = {
  render: () => (
    <DisclosureStage>
      <SettingsExample space={ops} lead={world.me.name} />
    </DisclosureStage>
  ),
};

export const AgentPermissions: Story = {
  render: () => (
    <PermissionsExample
      name={name}
      space={ops}
      mark={<AgentMark name={name} tone="tint-3" aria-hidden="true" />}
      harness={
        <HarnessLogo
          harness={harbor?.harness}
          namedBy={name}
          presentation="icon"
        />
      }
    />
  ),
};

export const SpaceSettingsOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell tab="Spaces" push={{ back: ops, title: "Settings" }}>
      <div style={{ paddingBlockStart: "var(--space-xs)" }}>
        <SettingsExample space={ops} lead={world.me.name} defaultOpen />
      </div>
    </PhoneStoryShell>
  ),
};
