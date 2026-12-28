import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { SpaceOverviewStory } from "../../../../sample/space-overview-story";

const meta = {
  title: "Spaces/Spaces/Get started",
  component: SpaceOverviewStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof SpaceOverviewStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const SetupAgentJoined: Story = {
  name: "Agent joined",
  args: { state: "setup-agent-joined" },
};

export const SetupAgentJoinedPhone: Story = {
  name: "Agent joined on a phone",
  args: { state: "setup-agent-joined", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SetupAgentIdle: Story = {
  name: "Agent idle",
  args: { state: "setup-agent-idle" },
};

export const SetupAgentIdlePhone: Story = {
  name: "Agent idle on a phone",
  args: { state: "setup-agent-idle", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SetupJoin: Story = {
  name: "Get started, one of two steps done",
  args: {
    state: "setup-join",
    setupCardLine: <SlotPlaceholder name="setupCardLine" layout="block" />,
  },
};

export const SetupJoinPhone: Story = {
  name: "Tool connected on a phone",
  args: { state: "setup-join", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SetupPersonal: Story = {
  name: "Get started, none of two steps done",
  args: { state: "setup-personal" },
};

export const SetupPersonalPhone: Story = {
  name: "Personal setup on a phone",
  args: { state: "setup-personal", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SetupPersonalLine: Story = {
  name: "Setup with a request outside the layout",
  args: { state: "setup-personal-line" },
};

export const SetupPersonalLinePhone: Story = {
  name: "Setup with a request outside the layout on a phone",
  args: { state: "setup-personal-line", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SetupWithRequest: Story = {
  name: "Setup below a request",
  args: { state: "setup-with-request" },
};

export const SetupWithRequestPhone: Story = {
  name: "Setup below a request on a phone",
  args: { state: "setup-with-request", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoRequiredStep: Story = {
  name: "Get started, no required step",
  args: { state: "new-space" },
  tags: ["rtl"],
};

export const NoRequiredStepPhone: Story = {
  name: "Get started on a phone",
  args: { state: "phone-new-space", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  tags: ["rtl"],
};

export const GetStarted: Story = {
  name: "Get started",
  args: { state: "new-space" },
};
