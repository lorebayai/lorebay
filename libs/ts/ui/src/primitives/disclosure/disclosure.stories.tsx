import type { Meta, StoryObj } from "@storybook/react-vite";
import { Asterisk } from "lucide-react";
import { Icon } from "../../icon";
import { Tile } from "../tile";
import { Disclosure, DisclosurePanel, DisclosureTrigger } from "./disclosure";
import {
  DisclosureStage,
  PermissionsExample,
  PhoneSettingsExample,
  SettingsExample,
} from "./disclosure.examples";

const meta = {
  title: "Primitives/Disclosure",
  component: Disclosure,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof Disclosure>;
export default meta;
type Story = StoryObj<typeof meta>;

export const AdvancedLine: Story = {
  render: () => (
    <DisclosureStage>
      <SettingsExample />
    </DisclosureStage>
  ),
};

export const AdvancedOpen: Story = {
  render: () => (
    <DisclosureStage>
      <SettingsExample defaultOpen />
    </DisclosureStage>
  ),
};

export const RowAction: Story = {
  render: () => (
    <PermissionsExample
      name="Harbor"
      space="Customer research"
      mark={<Tile letter="H" tone="tint-3" />}
      harness={<Icon icon={Asterisk} />}
    />
  ),
};

export const Inline: Story = {
  render: () => (
    <DisclosureStage>
      <Disclosure>
        <DisclosureTrigger variant="inline">What exactly</DisclosureTrigger>
        <DisclosurePanel>
          <p>It can read in the spaces it joins.</p>
        </DisclosurePanel>
      </Disclosure>
    </DisclosureStage>
  ),
};

export const InlineOnPhone: Story = {
  ...Inline,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <PhoneSettingsExample />,
};

export const WorstCase: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneSettingsExample
      space="カスタマーサポートとオペレーション"
      lead="Maximiliana Oyelaran-Featherstonehaugh"
    />
  ),
};

export const Disabled: Story = {
  render: () => (
    <DisclosureStage>
      <SettingsExample disabled />
    </DisclosureStage>
  ),
};
