import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../../primitives/button";
import { exampleServerOrigin } from "../../story-data/agent-connection";
import {
  exampleAgentJoinPrompt,
  exampleJoinCodes,
} from "../../story-data/agent-join-prompt";
import { space, world } from "../../story-data/world";
import { ManualCopy } from "./manual-copy";

const research = space("research");
if (!research) throw new Error("The sample world names the research space.");

const longPrompt = exampleAgentJoinPrompt(
  { name: research.name, slug: research.id },
  world.org,
  exampleJoinCodes.research,
);
const shortLink = `${exampleServerOrigin}/${world.org.slug}/${research.id}`;

const meta = {
  title: "Product/Shared/ManualCopy",
  component: ManualCopy,
  args: { value: longPrompt, label: "Join prompt to copy by hand" },
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "var(--space-reading-max)" }}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof ManualCopy>;

export default meta;
type Story = StoryObj<typeof meta>;

export const ShortLink: Story = {
  args: { value: shortLink, label: "Link to copy by hand" },
};

export const LongPrompt: Story = {};

export const LongPromptPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LongPromptDark: Story = {
  globals: { theme: "dark" },
};

export const RightToLeft: Story = {
  render: (args) => (
    <div dir="rtl">
      <ManualCopy {...args} />
    </div>
  ),
};

export const UnderItsAction: Story = {
  render: (args) => (
    <div style={{ display: "flex", flexWrap: "wrap", gap: "var(--space-xs)" }}>
      <Button variant="secondary">Copy the join prompt</Button>
      <ManualCopy {...args} />
    </div>
  ),
};
