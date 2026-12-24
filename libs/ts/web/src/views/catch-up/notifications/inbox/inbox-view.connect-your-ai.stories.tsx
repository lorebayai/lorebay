import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";

import { routePath } from "../../../../routes";
import { everySurface } from "../../../../sample/frame";
import { InboxStory } from "../../../../sample/inbox-story";
import {
  agentServer,
  firstSpace,
  joinTools,
  pluginRequest,
} from "../../../../sample/people";
import {
  AgentsAtWork,
  ConnectAiCard,
  ConnectAiSteps,
  ConnectedNextCard,
} from "../../../agents/connect-ai/connect-ai";
import { ConnectMessage } from "../../../agents/join-prompt/connect-message";
import {
  AddressStep,
  ClaudeConnect,
  type JoinTool,
} from "../../../agents/join-prompt/join-view";

type State =
  | "card"
  | "organization"
  | "claude-code-steps"
  | "codex-steps"
  | "claude-steps"
  | "other-steps"
  | "claude-code-connected"
  | "codex-connected"
  | "other-connected"
  | "invited"
  | "invited-connected"
  | "one-agent"
  | "several-agents";

const tools = joinTools(agentServer);
const address = `https://${agentServer}${routePath("inbox")}?namespace=01981c3e-7b10-7cc2-9f0e-4a7d2b6c8e15`;

function toolOf(state: State): JoinTool | undefined {
  const id = {
    "claude-code-steps": "claude-code",
    "codex-steps": "codex",
    "claude-steps": "claude-app",
    "other-steps": "cursor",
  }[state as string];
  return tools.find((tool) => tool.id === id);
}

function Steps({ tool, phone }: { tool: JoinTool; phone: boolean }) {
  const navigation = { released: everySurface };
  if (tool.kind === "message")
    return (
      <ConnectMessage
        tool={tool.id}
        message={firstSpace.message(tool.label)}
        byHand={tool.byHand}
        phone={phone}
        offline={false}
      />
    );
  if (tool.kind === "chat")
    return (
      <ClaudeConnect
        tool={tool}
        prompt={firstSpace.prompt}
        server=""
        connection="ready"
        phone={phone}
        offline={false}
        navigation={navigation}
        onConnectStart={() => undefined}
        onAdmin={() => undefined}
        onCheck={() => undefined}
      />
    );
  return (
    <AddressStep
      tool={tool}
      phone={phone}
      offline={false}
      navigation={navigation}
      onConnectStart={() => undefined}
    />
  );
}

function Empty({ state, phone }: { state: State; phone: boolean }) {
  const chosen = toolOf(state);
  const [open, setOpen] = useState(true);
  const [dismissed, setDismissed] = useState(false);
  if (state === "one-agent")
    return (
      <AgentsAtWork
        agent="Harbor"
        space="Crew launch"
        href={routePath("space", { namespace: world.org.slug, space: "crew" })}
      />
    );
  if (state === "several-agents")
    return <AgentsAtWork href={routePath("my_agents")} />;
  const ways = { phone, tools, onChoose: () => undefined };
  if (state === "claude-code-connected")
    return (
      <ConnectedNextCard
        {...ways}
        tool="claude-code"
        label="Claude Code"
        message={firstSpace.message("Claude Code")}
        plugin={
          dismissed
            ? undefined
            : {
                request: pluginRequest,
                onDismiss: () => {
                  setDismissed(true);
                },
              }
        }
      />
    );
  if (state === "codex-connected" || state === "invited-connected")
    return (
      <ConnectedNextCard
        {...ways}
        tool="codex"
        label="Codex"
        message={firstSpace.message("Codex")}
        secondary={state === "invited-connected"}
      />
    );
  if (state === "other-connected")
    return (
      <ConnectedNextCard
        {...ways}
        tool="claude-app"
        label="Claude"
        prompt={firstSpace.prompt}
      />
    );
  return (
    <>
      <ConnectAiCard
        organization={state === "organization" ? world.org.name : undefined}
        tools={tools}
        phone={phone}
        address={address}
        onChoose={() => undefined}
        line={<SlotPlaceholder name="inboxEmpty" layout="block" />}
      />
      {chosen && (
        <ConnectAiSteps
          label={chosen.label}
          phone={phone}
          open={open}
          onClose={() => {
            setOpen(false);
          }}
        >
          <Steps tool={chosen} phone={phone} />
        </ConnectAiSteps>
      )}
    </>
  );
}

function ConnectStory({
  state,
  phone = false,
}: {
  state: State;
  phone?: boolean;
}) {
  return (
    <InboxStory
      state="first-run"
      phone={phone}
      inboxBanner={
        state.startsWith("invited") ? (
          <SlotPlaceholder name="inboxBanner" layout="block" />
        ) : undefined
      }
      emptyCard={<Empty state={state} phone={phone} />}
    />
  );
}

const meta = {
  title: "Spaces/Requests/Waiting on you/Connect your AI",
  component: ConnectStory,
  parameters: { layout: "fullscreen" },
  args: { state: "card" },
} satisfies Meta<typeof ConnectStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function scenario(name: string, state: State, phone = false): Story {
  return {
    name,
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Card = scenario("Connect your AI", "card");
export const CardPhone = scenario("Connect your AI on a phone", "card", true);
export const Organization = scenario(
  "Connect your AI in an organization",
  "organization",
);
export const OrganizationPhone = scenario(
  "Connect your AI in an organization on a phone",
  "organization",
  true,
);
export const ClaudeCodeSteps = scenario(
  "Claude Code steps",
  "claude-code-steps",
);
export const ClaudeCodeStepsPhone = scenario(
  "Claude Code steps on a phone",
  "claude-code-steps",
  true,
);
export const CodexSteps = scenario("Codex steps", "codex-steps");
export const CodexStepsPhone = scenario(
  "Codex steps on a phone",
  "codex-steps",
  true,
);
export const ClaudeSteps = scenario("Claude steps", "claude-steps");
export const ClaudeStepsPhone = scenario(
  "Claude steps on a phone",
  "claude-steps",
  true,
);
export const OtherSteps = scenario("Another tool’s steps", "other-steps");
export const OtherStepsPhone = scenario(
  "Another tool’s steps on a phone",
  "other-steps",
  true,
);
export const ClaudeCodeConnected = scenario(
  "Claude Code connected",
  "claude-code-connected",
);
export const ClaudeCodeConnectedPhone = scenario(
  "Claude Code connected on a phone",
  "claude-code-connected",
  true,
);
export const CodexConnected = scenario("Codex connected", "codex-connected");
export const CodexConnectedPhone = scenario(
  "Codex connected on a phone",
  "codex-connected",
  true,
);
export const OtherConnected = scenario(
  "Another tool connected",
  "other-connected",
);
export const OtherConnectedPhone = scenario(
  "Another tool connected on a phone",
  "other-connected",
  true,
);
export const Invited = scenario(
  "Connect your AI with an invitation waiting",
  "invited",
);
export const InvitedPhone = scenario(
  "Connect your AI with an invitation waiting on a phone",
  "invited",
  true,
);
export const InvitedConnected = scenario(
  "Codex connected with an invitation waiting",
  "invited-connected",
);
export const InvitedConnectedPhone = scenario(
  "Codex connected with an invitation waiting on a phone",
  "invited-connected",
  true,
);
export const OneAgent = scenario("One agent at work", "one-agent");
export const OneAgentPhone = scenario(
  "One agent at work on a phone",
  "one-agent",
  true,
);
export const SeveralAgents = scenario(
  "Several agents at work",
  "several-agents",
);
export const SeveralAgentsPhone = scenario(
  "Several agents at work on a phone",
  "several-agents",
  true,
);
