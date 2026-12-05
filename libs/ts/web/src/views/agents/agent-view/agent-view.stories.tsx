import { AgentViewStory } from "../../../sample/agent-view-story";
import type { Meta, StoryObj } from "@storybook/react-vite";

const meta = {
  title: "Agents/Agent view",
  component: AgentViewStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof AgentViewStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(state: string, phone = false): Story {
  return {
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}
export const AddSpace: Story = { ...story("add-space"), name: "Add a space" };
export const AddSpacePhone: Story = {
  ...story("add-space", true),
  name: "Add a space on a phone",
};
export const AsPage: Story = { ...story("as-page"), name: "As a page" };
export const AsPagePhone: Story = {
  ...story("as-page", true),
  name: "As a page on a phone",
};
export const Default: Story = { ...story("default"), name: "Waits on you" };
export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Waits on you on a phone",
};
export const Disconnected: Story = {
  ...story("disconnected"),
  name: "Recently disconnected",
};
export const DisconnectedPhone: Story = {
  ...story("disconnected", true),
  name: "Recently disconnected on a phone",
};
export const Failed: Story = { ...story("failed"), name: "Failed" };
export const FailedPhone: Story = {
  ...story("failed", true),
  name: "Failed on a phone",
};
export const HeldByPolicy: Story = {
  ...story("held-by-policy"),
  name: "Held by a policy",
};
export const HeldByPolicyPhone: Story = {
  ...story("held-by-policy", true),
  name: "Held by a policy on a phone",
};
export const Loading: Story = { ...story("loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading on a phone",
};
export const NoAccess: Story = { ...story("no-access"), name: "No access" };
export const NoAccessPhone: Story = {
  ...story("no-access", true),
  name: "No access on a phone",
};
export const NoTasks: Story = { ...story("no-tasks"), name: "No tasks yet" };
export const NoTasksPhone: Story = {
  ...story("no-tasks", true),
  name: "No tasks yet on a phone",
};
export const NotFound: Story = { ...story("not-found"), name: "Not found" };
export const NotFoundPhone: Story = {
  ...story("not-found", true),
  name: "Not found on a phone",
};
export const Offline: Story = { ...story("offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline on a phone",
};
export const Panel: Story = { ...story("panel"), name: "Side panel" };
export const PanelPhone: Story = {
  ...story("panel", true),
  name: "Side panel on a phone",
};
export const Phone: Story = { ...story("phone", true), name: "Phone" };
export const PhoneWorking: Story = {
  ...story("phone-working", true),
  name: "Phone · working",
};
export const PhoneWorkingPhone: Story = {
  ...story("phone-working", true),
  name: "Phone · working on a phone",
};
export const Quiet: Story = { ...story("quiet"), name: "Quiet" };
export const QuietPhone: Story = {
  ...story("quiet", true),
  name: "Quiet on a phone",
};
export const ReadOnly: Story = {
  ...story("read-only"),
  name: "Read-only hold",
};
export const ReadOnlyPhone: Story = {
  ...story("read-only", true),
  name: "Read-only hold on a phone",
};
export const Unattended: Story = {
  ...story("unattended"),
  name: "Add an unattended run",
};
export const UnattendedPhone: Story = {
  ...story("unattended", true),
  name: "Add an unattended run on a phone",
};
export const UnattendedListed: Story = {
  ...story("unattended-listed"),
  name: "Unattended run sign-in",
};
export const UnattendedListedPhone: Story = {
  ...story("unattended-listed", true),
  name: "Unattended run sign-in on a phone",
};
export const UnusedSignIn: Story = {
  ...story("unused-sign-in"),
  name: "Unused sign-in · 45 days",
};
export const UnusedSignInPhone: Story = {
  ...story("unused-sign-in", true),
  name: "Unused sign-in · 45 days on a phone",
};
export const Viewer: Story = { ...story("viewer"), name: "Viewer" };
export const ViewerPhone: Story = {
  ...story("viewer", true),
  name: "Viewer on a phone",
};
export const WorstCase: Story = {
  ...story("worst-case"),
  name: "40 agents · long and non-Latin names",
};
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "40 agents · long and non-Latin names on a phone",
};
export const TheAgentView: Story = {
  ...story("default"),
  name: "The agent view",
};
export const TheAgentViewOnAPhone: Story = {
  ...story("phone", true),
  name: "The agent view on a phone",
};
