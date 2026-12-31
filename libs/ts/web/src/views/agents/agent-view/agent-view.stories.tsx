import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import { world } from "@lorebay/ui/story-data";
import { routePath, type RouteId } from "../../../routes";
import { sharedFrame } from "../../../sample/frame";
import { blockingAgentTask } from "../../../sample/agent-status";
import { sampleReader } from "../../../sample/story-account";
import { SpaceStoryDestination } from "../../../sample/space-story-route";
import { useSpaceStorySession } from "../../../sample/story-session";
import { FrameWebBase } from "../../../shell/app-frame";
import { useState } from "react";
import { expect, waitFor, within } from "storybook/test";
import {
  joinTargets,
  larkRecord,
  moss,
  renamePrompt,
} from "../../../sample/people";
import { refuseClipboard } from "../../../sample/story-clipboard";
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

export const Failed: Story = {
  ...story("failed"),
  name: "Failed agent",
  play: async ({ canvas }) => {
    const failed = canvas.getAllByText("Failed", { exact: true });
    await expect(failed.length).toBeGreaterThanOrEqual(1);
    await expect(failed[0]).toBeVisible();
  },
};

export const FailedPhone: Story = {
  ...story("failed", true),
  name: "Failed agent on a phone",
  play: Failed.play,
};

export const Blocked: Story = {
  ...story("blocked"),
  name: "Blocked agent",
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("link", { name: blockingAgentTask.key }),
    ).toHaveAttribute("href", blockingAgentTask.href);
  },
};

export const BlockedPhone: Story = {
  ...story("blocked", true),
  name: "Blocked agent on a phone",
  play: Blocked.play,
};
export const PluginSuggested: Story = {
  ...story("plugin-suggested"),
  name: "Plugin suggested",
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /Sign-ins/u }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "Suggested: add the plugin" }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "What it does" }),
    );
    const added = await page.findByText("Added it already? Start a new chat.");
    // The popover or sheet opens with a fade.
    await waitFor(() => expect(added).toBeVisible());
  },
};
export const PluginSuggestedPhone: Story = {
  ...story("plugin-suggested", true),
  name: "Plugin suggested on a phone",
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Spaces, sign-ins, details" }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: /Sign-ins/u }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "Suggested: add the plugin" }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "What it does" }),
    );
    const added = await page.findByText("Added it already? Start a new chat.");
    await waitFor(() => expect(added).toBeVisible());
  },
};
export const AsPage: Story = { ...story("as-page"), name: "As a page" };
export const AsPagePhone: Story = {
  ...story("as-page", true),
  name: "As a page on a phone",
};
export const Default: Story = {
  ...story("default"),
  name: "Waits on you",
  args: {
    state: "default",
    agentViewLines: <SlotPlaceholder name="agentViewLines" layout="block" />,
  },
};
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
export const NotSponsor: Story = {
  ...story("not-sponsor"),
  name: "Not the sponsor",
};
export const NotSponsorPhone: Story = {
  ...story("not-sponsor", true),
  name: "Not the sponsor on a phone",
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

export const AgentPromptCopyRefused: Story = {
  ...TheAgentView,
  name: "Agent prompt copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Copy prompt" }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Copy a rename prompt" }),
    );
    const dialog = within(
      await page.findByRole("dialog", { name: "Copy a rename prompt" }),
    );
    await userEvent.click(
      await dialog.findByRole("button", { name: "Copy a rename prompt" }),
    );
    await expect(
      await dialog.findByLabelText("Text to copy by hand"),
    ).toHaveTextContent(renamePrompt(larkRecord));
  },
};

export const AgentJoinPromptCopyRefused: Story = {
  ...AddSpace,
  name: "Agent add-space prompt copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(
      await page.findByRole("dialog", { name: "Copy the join prompt" }),
    );
    const prompt = joinTargets(moss.name).find(
      ({ id }) => !moss.spaces.some((space) => space.id === id),
    )?.prompt;
    if (!prompt) throw new Error("Missing an eligible space join prompt.");
    await userEvent.click(
      await dialog.findByRole("button", { name: "Copy the join prompt" }),
    );
    await expect(
      await dialog.findByLabelText("Text to copy by hand"),
    ).toHaveTextContent(prompt);
  },
};

export const UnattendedCodeCopyRefused: Story = {
  ...Unattended,
  name: "Unattended run code copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /Continue as Elena Ortiz/u }),
    );
    const choose = page.queryByRole("button", { name: "Show one-time code" });
    if (choose) await userEvent.click(choose);
    const dialog = within(
      await page.findByRole("dialog", { name: "One-time code" }),
    );
    const code = await dialog.findByText(/^\d{6}$/u);
    const value = code.textContent;
    await userEvent.click(dialog.getByRole("button", { name: "Copy code" }));
    await expect(
      await dialog.findByLabelText("Text to copy by hand"),
    ).toHaveTextContent(value);
  },
};

const mountedAgentBase = "/rowanfield/crew/files";
const agentAddress = routePath("agent", { name: "lark" });

function MountedAgent({
  phone,
  withRoster,
}: {
  phone: boolean;
  withRoster: boolean;
}) {
  const session = useSpaceStorySession();
  const [href, setHref] = useState(agentAddress);
  const routes: readonly RouteId[] = withRoster
    ? ["agent", "my_agents"]
    : ["agent"];
  return (
    <FrameWebBase.Provider value={mountedAgentBase}>
      <SpaceStoryDestination
        href={href}
        session={session}
        signedIn={sampleReader(sharedFrame.viewer)}
        phone={phone}
        restrictedTo={routes}
        navigate={setHref}
        onBack={() => {
          setHref(agentAddress);
        }}
      />
    </FrameWebBase.Provider>
  );
}

function agentRosterLink(withRoster: boolean): NonNullable<Story["play"]> {
  return async ({ canvas, userEvent }) => {
    await expect(
      await canvas.findByRole("heading", { name: "Lark" }),
    ).toBeVisible();
    if (!withRoster) {
      await expect(
        canvas.queryByRole("link", { name: /^(Back to )?My agents$/u }),
      ).not.toBeInTheDocument();
      return;
    }
    const link = canvas.getByRole("link", {
      name: /^(Back to )?My agents$/u,
    });
    await expect(link).toHaveAttribute(
      "href",
      mountedAgentBase +
        routePath("my_agents") +
        "?namespace=" +
        world.org.slug,
    );
    let native = false;
    link.ownerDocument.addEventListener(
      "click",
      (event) => {
        native = !event.defaultPrevented;
        event.preventDefault();
      },
      { once: true },
    );
    link.dispatchEvent(
      new MouseEvent("click", {
        bubbles: true,
        cancelable: true,
        ctrlKey: true,
      }),
    );
    await expect(native).toBe(true);
    await userEvent.click(link);
    await expect(
      await canvas.findByRole("heading", { name: "My agents" }),
    ).toBeVisible();
  };
}

export const DirectAgentOnly: Story = {
  name: "Agent record with My agents withheld",
  render: () => <MountedAgent phone={false} withRoster={false} />,
  play: agentRosterLink(false),
};

export const DirectAgentOnlyPhone: Story = {
  name: "Agent record with My agents withheld on a phone",
  render: () => <MountedAgent phone withRoster={false} />,
  globals: { viewport: { value: "phone", isRotated: false } },
  play: agentRosterLink(false),
};

export const DirectAgentRoster: Story = {
  name: "The Agent breadcrumb opens My agents at a mounted address",
  render: () => <MountedAgent phone={false} withRoster />,
  play: agentRosterLink(true),
};

export const DirectAgentRosterPhone: Story = {
  name: "The Agent back link opens My agents at a mounted address",
  render: () => <MountedAgent phone withRoster />,
  globals: { viewport: { value: "phone", isRotated: false } },
  play: agentRosterLink(true),
};
