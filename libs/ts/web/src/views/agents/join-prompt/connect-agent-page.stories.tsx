import { EnlargedText, world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { action } from "storybook/actions";
import { expect, within } from "storybook/test";
import { AppFrame } from "../../../shell/app-frame";
import { everySurface, sharedFrame } from "../../../sample/frame";
import {
  agentServer,
  agentSpaces,
  cedar,
  joinTargets,
  joinTools,
  pluginRequest,
  codexPluginRequest,
  stressNames,
} from "../../../sample/people";
import {
  ConnectAgentPage,
  type ConnectAgentPageProps,
} from "./connect-agent-page";
import type { ToolConnection } from "./join-view";

function ConnectHarness({
  phone = false,
  initialToolId = "codex",
  initialConnection = "ready",
  inSpace = true,
  joined,
  error,
  loading = false,
  longNames = false,
}: {
  phone?: boolean;
  initialToolId?: string;
  initialConnection?: ToolConnection;
  inSpace?: boolean;
  joined?: ConnectAgentPageProps["joined"];
  error?: string;
  loading?: boolean;
  longNames?: boolean;
}) {
  const baseTargets = joinTargets();
  const targets = longNames
    ? [
        {
          id: "long",
          name: stressNames[0],
          prompt: baseTargets[0]?.prompt,
        },
        ...baseTargets,
      ]
    : baseTargets;
  const tools = joinTools(agentServer);
  const [toolId, setToolId] = useState(initialToolId);
  const [targetId, setTargetId] = useState(targets[0]?.id ?? "crew");
  const [connection, setConnection] =
    useState<ToolConnection>(initialConnection);
  const [server, setServer] = useState(agentServer);

  const target = targets.find((item) => item.id === targetId) ?? targets[0];
  const tool = tools.find((item) => item.id === toolId) ?? tools[0];
  if (!target) throw new Error("Missing join target sample.");

  const page = (
    <ConnectAgentPage
      namespace={world.org.name}
      released={everySurface}
      navigation={{ namespace: world.org.slug, released: everySurface }}
      view="connect"
      tools={tools}
      tool={tool}
      targets={targets}
      target={target}
      inSpace={inSpace}
      connected={connection === "connected" || connection === "linked"}
      connection={connection}
      joined={joined}
      phone={phone}
      offline={false}
      ownServer={server === agentServer}
      server={server}
      error={error}
      loading={loading}
      onRetry={action("Retry")}
      onToolChange={(id) => {
        if (id) {
          setToolId(id);
          setConnection("ready");
        }
      }}
      onTargetChange={setTargetId}
      onShowMessage={action("Show message")}
      onConnectStart={() => {
        setConnection("waiting");
      }}
      onAdmin={() => {
        setConnection("admin");
      }}
      onCheck={action("Check connection")}
      onViewChange={action("View change")}
      onServerChange={setServer}
      onConnect={action("Connect")}
      onClose={action("Close")}
      onDone={action("Done")}
    />
  );

  if (phone) {
    return (
      <div
        style={{
          minBlockSize: "100dvh",
          background: "var(--color-surface-raised)",
        }}
      >
        {page}
      </div>
    );
  }
  return (
    <AppFrame
      {...sharedFrame}
      area="agents"
      hideDesktopHeader
      singleKeyShortcuts={false}
      onNavigate={action("Navigate")}
      onSignOut={action("Sign out")}
    >
      {page}
    </AppFrame>
  );
}

const meta = {
  title: "Agents/Join prompt/Connect agent page",
  component: ConnectHarness,
  parameters: { layout: "fullscreen" },
  args: { phone: false },
} satisfies Meta<typeof ConnectHarness>;

export default meta;
type Story = StoryObj<typeof meta>;

const phoneViewport = { viewport: { value: "phone", isRotated: false } };

export const Ready: Story = {
  name: "Connect Codex",
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByRole("button", { name: /^Copy$/u })).toBeVisible();
  },
};

export const ReadyPhone: Story = {
  name: "Connect Codex on a phone",
  args: { phone: true },
  globals: phoneViewport,
};

export const FirstSpace: Story = {
  name: "First space",
  args: { inSpace: false },
};

export const FirstSpacePhone: Story = {
  name: "First space on a phone",
  args: { inSpace: false, phone: true },
  globals: phoneViewport,
};

export const Waiting: Story = {
  name: "Waiting for Codex",
  args: { initialConnection: "waiting" },
};

export const WaitingPhone: Story = {
  name: "Waiting for Codex on a phone",
  args: { initialConnection: "waiting", phone: true },
  globals: phoneViewport,
};

export const Claude: Story = {
  name: "Connect Claude",
  args: { initialToolId: "claude-app" },
};

export const ClaudePhone: Story = {
  name: "Connect Claude on a phone",
  args: { initialToolId: "claude-app", phone: true },
  globals: phoneViewport,
};

export const Connected: Story = {
  name: "Codex connected",
  args: { initialConnection: "connected" },
};

export const ConnectedPhone: Story = {
  name: "Codex connected on a phone",
  args: { initialConnection: "connected", phone: true },
  globals: phoneViewport,
};

export const DoneCodex: Story = {
  name: "Agent joined (Codex plugin)",
  args: {
    joined: {
      agentId: "agent-quill",
      agentName: cedar.name,
      spaceId: agentSpaces[0].id,
      spaceName: agentSpaces[0].name,
      harness: "codex",
      tone: "tint-1",
      plugin: {
        request: codexPluginRequest,
        tool: "codex",
        onDismiss: action("Dismiss"),
      },
    },
  },
};

export const DoneCodexPhone: Story = {
  name: "Agent joined (Codex plugin) on a phone",
  args: {
    phone: true,
    joined: {
      agentId: "agent-quill",
      agentName: cedar.name,
      spaceId: agentSpaces[0].id,
      spaceName: agentSpaces[0].name,
      harness: "codex",
      tone: "tint-1",
      plugin: {
        request: codexPluginRequest,
        tool: "codex",
        onDismiss: action("Dismiss"),
      },
    },
  },
  globals: phoneViewport,
};

export const DoneClaudeCode: Story = {
  name: "Agent joined (Claude Code plugin)",
  args: {
    joined: {
      agentId: "agent-quill",
      agentName: cedar.name,
      spaceId: agentSpaces[0].id,
      spaceName: agentSpaces[0].name,
      harness: "claude",
      tone: "tint-2",
      plugin: {
        request: pluginRequest,
        tool: "claude-code",
        onDismiss: action("Dismiss"),
      },
    },
  },
};

export const LongNames: Story = {
  name: "Long space name",
  args: { longNames: true },
};

export const ServerRefusal: Story = {
  name: "Server refusal",
  args: { error: "Lorebay couldn’t check that tool right now. Try again." },
};

export const Loading: Story = {
  name: "Loading message",
  args: { loading: true },
};

export const Enlarged: Story = {
  name: "200% text on a phone",
  args: { phone: true },
  globals: phoneViewport,
  render: (args) => (
    <EnlargedText>
      <ConnectHarness {...args} />
    </EnlargedText>
  ),
};

export const Rtl: Story = {
  name: "Right to left",
  tags: ["rtl"],
};

export const OtherToolCursor: Story = {
  name: "Connect Cursor (address + join prompt)",
  args: { initialToolId: "cursor" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      canvas.getByRole("button", { name: "Copy prompt" }),
    ).toBeVisible();
  },
};

export const ReadMessageOpened: Story = {
  name: "Read the message opened",
  play: async ({ canvasElement, userEvent }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      canvas.getByRole("button", { name: "Read the message" }),
    );
  },
};

export const OtherWaysOpened: Story = {
  name: "Other ways to connect opened",
  play: async ({ canvasElement, userEvent }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      canvas.getByRole("button", { name: "Other ways to connect" }),
    );
  },
};

export const ClaudeManagedOpened: Story = {
  name: "My company manages Claude opened",
  args: { initialToolId: "claude-app" },
  play: async ({ canvasElement, userEvent }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      canvas.getByRole("button", { name: "My company manages Claude" }),
    );
  },
};

export const DoneWhatItDoesOpened: Story = {
  name: "Done with What it does opened",
  args: {
    joined: {
      agentId: cedar.id,
      agentName: cedar.name,
      spaceId: agentSpaces[0].id,
      spaceName: agentSpaces[0].name,
      harness: "codex",
      tone: "tint-1",
      plugin: {
        request: codexPluginRequest,
        tool: "codex",
        onDismiss: action("Dismiss"),
      },
    },
  },
  play: async ({ canvasElement, userEvent }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "What it does" }));
  },
};

export const ToolPickerOpened: Story = {
  name: "Tool picker opened",
  play: async ({ canvasElement, userEvent }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("combobox", { name: "Tool" }));
  },
};
