import { world } from "@lorebay/ui/story-data";
import { useState } from "react";
import { action } from "storybook/actions";
import {
  agentServer,
  agentsHref,
  joinTargets,
  joinTools,
  pluginRequest,
} from "../../../sample/people";
import {
  refuseClipboard,
  trackClipboardRefusal,
} from "../../../sample/story-clipboard";
import { everySurface } from "../../../sample/frame";
import { JoinFlow, type ToolConnection } from "./join-view";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, waitFor, within } from "storybook/test";
import { PeopleAgentsStory } from "../../../sample/people-agents-story";
import { personalSpaceNamespace } from "../../../sample/personal-space";
import { sampleBases } from "../../../sample/ways-in";
import { Button } from "@lorebay/ui/button";
import { FrameWebBase } from "../../../shell/app-frame";

const meta = {
  title: "Agents/Join prompt/Join and connect",
  component: PeopleAgentsStory,
  parameters: { layout: "fullscreen" },
  args: { mode: "default" },
} satisfies Meta<typeof PeopleAgentsStory>;
export default meta;

type Story = StoryObj<typeof meta>;

function story(mode: string, phone = false): Story {
  return {
    args: { mode, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const CopyTheJoinPrompt: Story = {
  ...story("join-prompt"),
  name: "Copy the join prompt",
};

export const CopyTheJoinPromptPhone: Story = {
  ...story("join-prompt", true),
  name: "Copy the join prompt on a phone",
};

export const CopyTheJoinPromptNoConnection: Story = {
  ...story("join-prompt-ready"),
  name: "Copy the join prompt, no connected tool",
};

export const CopyTheJoinPromptNoConnectionPhone: Story = {
  ...story("join-prompt-ready", true),
  name: "Copy the join prompt, no connected tool on a phone",
};

function ConfirmedJoined({
  phone = false,
  tool = "codex",
}: {
  phone?: boolean;
  tool?: "claude-code" | "codex";
}) {
  const target = joinTargets()[0];
  if (!target) throw new Error("Missing the Crew join target.");
  return (
    <JoinFlow
      view="prompt"
      released={everySurface}
      target={target}
      targets={[target]}
      namespace={world.org.name}
      tools={joinTools(agentServer)}
      onToolChange={action("Choose tool")}
      onShowMessage={action("Show message")}
      connected
      phone={phone}
      overlay={!phone}
      offline={false}
      connection="connected"
      server={agentServer}
      ownServer
      onServerChange={action("Server")}
      onCheck={action("Check")}
      onConnectStart={action("Connect start")}
      onAdmin={action("Admin")}
      onTargetChange={action("Choose space")}
      onConnect={action("Connect")}
      onViewChange={action("View")}
      onClose={action("Close")}
      joined={{
        agentName: "Juno",
        spaceName: target.name,
        harness: tool === "codex" ? "codex" : "claude",
        tone: "tint-1",
        plugin: {
          request: pluginRequest,
          tool,
          onDismiss: action("Dismiss plugin"),
        },
      }}
    />
  );
}

export const PluginSuggested: Story = {
  name: "Plugin suggested",
  render: () => <ConfirmedJoined />,
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(await page.findByRole("dialog"));
    await waitFor(async () => {
      await expect(
        dialog.getByRole("heading", {
          level: 3,
          name: "Juno joined Crew launch",
        }),
      ).toBeVisible();
      await expect(
        dialog.getByRole("button", { name: "Copy plugin request" }),
      ).toBeVisible();
      await expect(dialog.getByRole("button", { name: "Done" })).toBeVisible();
    });
  },
};

export const PluginSuggestedPhone: Story = {
  name: "Plugin suggested on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <ConfirmedJoined phone />,
  play: PluginSuggested.play,
};

export const PluginSuggestedAfterConnecting: Story = {
  name: "Plugin suggested after connecting",
  render: () => <ConfirmedJoined />,
};

export const CodexPluginSuggested: Story = {
  name: "Codex plugin suggested",
  render: () => <ConfirmedJoined tool="codex" />,
  play: PluginSuggested.play,
};

export const CodexPluginSuggestedPhone: Story = {
  name: "Codex plugin suggested on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <ConfirmedJoined phone tool="codex" />,
  play: PluginSuggested.play,
};

export const PluginRequestCopyRefused: Story = {
  name: "Plugin request copy refused",
  render: () => <ConfirmedJoined />,
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(await page.findByRole("dialog"));
    const button = await dialog.findByRole("button", {
      name: "Copy plugin request",
    });
    await userEvent.click(button);
    await expect(
      await dialog.findByLabelText("Text to copy by hand"),
    ).toHaveTextContent(pluginRequest);
  },
};

export const MessageShown: Story = {
  ...story("message-shown"),
  name: "Connected, message shown",
};

export const MessageShownPhone: Story = {
  ...story("message-shown", true),
  name: "Connected, message shown on a phone",
};

export const ConnectATool: Story = {
  ...story("connect-tool"),
  name: "Connect a tool",
};

export const ConnectAToolPhone: Story = {
  ...story("connect-tool", true),
  name: "Connect a tool on a phone",
};

export const ConnectCodex: Story = {
  ...story("connect-codex"),
  name: "Connect Codex",
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const copy = await page.findByRole("button", { name: "Copy message" });
    await waitFor(() => expect(copy).toBeVisible());
    await expect(
      page.getByRole("button", { name: "Other ways to connect" }),
    ).toHaveAttribute("aria-expanded", "false");
  },
};

export const ConnectCodexPhone: Story = {
  ...story("connect-codex", true),
  name: "Connect Codex on a phone",
  play: ConnectCodex.play,
};

export const ConnectAntigravity: Story = {
  ...story("connect-antigravity"),
  name: "Connect Antigravity",
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const copy = await page.findByRole("button", { name: "Copy message" });
    await waitFor(() => expect(copy).toBeVisible());
    await expect(
      page.getByRole("button", { name: "Other ways to connect" }),
    ).toHaveAttribute("aria-expanded", "false");
  },
};

export const ConnectAntigravityPhone: Story = {
  ...story("connect-antigravity", true),
  name: "Connect Antigravity on a phone",
  play: ConnectAntigravity.play,
};

export const WaitingForAntigravity: Story = {
  ...story("connect-antigravity-waiting"),
  name: "Waiting for Antigravity",
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const waiting = await page.findByText(/Waiting for Antigravity…/u);
    await waitFor(() => expect(waiting).toBeVisible());
  },
};

export const AntigravityMessageShown: Story = {
  ...story("antigravity-message-shown"),
  name: "Antigravity connected, message shown",
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const done = await page.findByText(
      "When Antigravity says it joined, you're done.",
    );
    await waitFor(() => expect(done).toBeVisible());
    await expect(page.queryByText(/Waiting for Antigravity…/u)).toBeNull();
  },
};

export const AntigravityMessageShownPhone: Story = {
  ...story("antigravity-message-shown", true),
  name: "Antigravity connected, message shown on a phone",
  play: AntigravityMessageShown.play,
};

export const DoItByHand: Story = {
  ...story("connect-codex"),
  name: "Do it by hand",
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Other ways to connect" }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "Do it by hand" }),
    );
    const steps = await page.findByText(/choose Streamable HTTP/u);
    // The panel opens with a fade.
    await waitFor(() => expect(steps).toBeVisible());
  },
};

export const ConnectClaude: Story = {
  ...story("connect-claude"),
  name: "Connect Claude",
};

export const ConnectClaudePhone: Story = {
  ...story("connect-claude", true),
  name: "Connect Claude on a phone",
};

export const ConnectCursor: Story = {
  ...story("connect-cursor"),
  name: "Connect Cursor",
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const copy = await page.findByRole("button", { name: "Copy address" });
    await waitFor(() => expect(copy).toBeVisible());
  },
};

export const ConnectCursorPhone: Story = {
  ...story("connect-cursor", true),
  name: "Connect Cursor on a phone",
  play: ConnectCursor.play,
};

export const PickATool: Story = { ...story("pick-tool"), name: "Pick a tool" };

export const PickAToolPhone: Story = {
  ...story("pick-tool", true),
  name: "Pick a tool on a phone",
};

export const WaitingForClaudeCode: Story = {
  ...story("connect-waiting"),
  name: "Waiting for Claude Code",
};

export const WaitingForClaudeCodePhone: Story = {
  ...story("connect-waiting", true),
  name: "Waiting for Claude Code on a phone",
};

export const WaitingForCodex: Story = {
  ...story("connect-codex-waiting"),
  name: "Waiting for Codex",
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const waiting = await page.findByText(/Waiting for Codex…/u);
    // A phone's sheet fades in.
    await waitFor(() => expect(waiting).toBeVisible());
  },
};

export const WaitingForCodexPhone: Story = {
  ...story("connect-codex-waiting", true),
  name: "Waiting for Codex on a phone",
  play: WaitingForCodex.play,
};

export const ToolConnected: Story = {
  ...story("connected"),
  name: "Tool connected",
};

export const ToolConnectedPhone: Story = {
  ...story("connected", true),
  name: "Tool connected on a phone",
};

export const ConnectionExpired: Story = {
  ...story("connect-expired"),
  name: "Connection expired",
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const check = await page.findByRole("button", { name: "Check connection" });
    await waitFor(() => expect(check).toBeVisible());
  },
};

export const ConnectionExpiredPhone: Story = {
  ...story("connect-expired", true),
  name: "Connection expired on a phone",
  play: ConnectionExpired.play,
};

export const WaitingForAdmin: Story = {
  ...story("admin-waiting"),
  name: "Waiting for Admin",
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const check = await page.findByRole("button", { name: "Check connection" });
    await waitFor(() => expect(check).toBeVisible());
    await expect(
      page.getByRole("button", { name: "Copy link again" }),
    ).toBeVisible();
  },
};

export const WaitingForAdminPhone: Story = {
  ...story("admin-waiting", true),
  name: "Waiting for Admin on a phone",
  play: WaitingForAdmin.play,
};

export const PromptCopyRefused: Story = {
  ...CopyTheJoinPrompt,
  name: "Join prompt copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(await page.findByRole("dialog"));
    const copy = dialog.getByRole("button", {
      name: "Copy prompt",
    });
    await userEvent.click(copy);
    await expect(
      await dialog.findByText(/Press (Ctrl\+|⌘)C to copy/u),
    ).toBeVisible();
    await waitFor(() =>
      expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
        joinTargets()[0]?.prompt,
      ),
    );
  },
};

export const WholeMessageShown: Story = {
  ...ConnectATool,
  name: "Whole message shown",
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Other ways to connect" }),
    );
    const toggle = await page.findByRole("button", {
      name: "Read the message",
    });
    await expect(
      page.queryByText(/These are the steps for connecting/u),
    ).toBeNull();
    await userEvent.click(toggle);
    await expect(toggle).toHaveAttribute("aria-expanded", "true");
    await waitFor(() =>
      expect(
        page.getByText(/These are the steps for connecting/u),
      ).toBeVisible(),
    );
  },
};

export const MessageCopyRefused: Story = {
  ...ConnectATool,
  name: "Message copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const tool = joinTools(agentServer).find(({ id }) => id === "claude-code");
    if (tool?.kind !== "message" || !tool.message)
      throw new Error("Missing the Claude Code message.");
    await userEvent.click(
      await page.findByRole("button", { name: "Copy message" }),
    );
    await expect(
      await page.findByText(/Press (Ctrl\+|⌘)C to copy/u),
    ).toBeVisible();
    await waitFor(() =>
      expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
        tool.message,
      ),
    );
  },
};

export const ChatNameCopyRefused: Story = {
  ...ConnectClaude,
  name: "Chat connector name copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Copy name" }),
    );
    await expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
      `Lorebay · ${world.org.slug}`,
    );
  },
};

export const ConnectionCopyRefused: Story = {
  ...ConnectClaude,
  name: "Connection address copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Copy address" }),
    );
    await expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
      agentsHref,
    );
  },
};

export const ClaudePromptCopyRefused: Story = {
  ...ConnectClaude,
  name: "Claude prompt copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Copy prompt" }),
    );
    await expect(
      await page.findByLabelText("Text to copy by hand"),
    ).toHaveTextContent(joinTargets()[0]?.prompt ?? "");
  },
};

function ThreeTools({
  offline = false,
  space,
}: {
  offline?: boolean;
  space?: string;
}) {
  const tools = joinTools(agentServer).slice(0, 3);
  const first = joinTargets()[0];
  const target = first && { ...first, name: space ?? first.name };
  const [tool, setTool] = useState(tools[1]);
  const [server, setServer] = useState(agentServer);
  const [connection, setConnection] = useState<ToolConnection>("ready");
  if (!target) throw new Error("Missing the Crew join target.");
  return (
    <JoinFlow
      view="connect"
      released={everySurface}
      target={target}
      targets={[target]}
      namespace={world.org.name}
      tools={tools}
      tool={tool}
      onToolChange={(id) => {
        setTool(joinTools(server).find((choice) => choice.id === id));
        setConnection("ready");
      }}
      onShowMessage={() => {
        setConnection("shown");
      }}
      connected={connection === "connected"}
      phone={false}
      offline={offline}
      connection={connection}
      server={server}
      ownServer={[agentServer, ""].includes(server.trim())}
      onServerChange={setServer}
      onCheck={() => {
        setConnection("connected");
      }}
      onConnectStart={() => {
        setConnection("waiting");
      }}
      onAdmin={() => {
        setConnection("admin");
      }}
      onTargetChange={action("Choose space")}
      onConnect={action("Connect tool")}
      onViewChange={action("Open join prompt")}
      onClose={action("Close join prompt")}
    />
  );
}

export const ConnectThreeTools: Story = {
  name: "Connect a tool, three tools",
  render: () => <ThreeTools />,
};

export const Offline: Story = { render: () => <ThreeTools offline /> };

export const LongSpaceName: Story = {
  name: "Long space name",
  render: () => <ThreeTools space={world.worstCase.spaceName} />,
};

function CustomServerJoin() {
  const [server, setServer] = useState(agentServer);
  const [toolId, setToolId] = useState<string>();
  const [connector, setConnector] = useState(true);
  const tools = joinTools(server, personalSpaceNamespace);
  const target = { id: "", name: personalSpaceNamespace.name, prompt: "" };
  return (
    <FrameWebBase.Provider value={sampleBases.web}>
      <Button
        onClick={() => {
          setConnector(!connector);
        }}
      >
        {connector ? "Withhold connector link" : "Restore connector link"}
      </Button>
      <JoinFlow
        view="connect"
        released={everySurface}
        target={target}
        targets={[target]}
        namespace={personalSpaceNamespace.name}
        navigation={{
          namespace: world.me.personal,
          released: everySurface,
          restrictedTo: connector ? undefined : [],
        }}
        tools={tools}
        tool={tools.find(({ id }) => id === toolId)}
        onToolChange={setToolId}
        onShowMessage={setToolId}
        connected={false}
        phone={false}
        offline={false}
        connection="ready"
        server={server}
        ownServer={[agentServer, ""].includes(server.trim())}
        onServerChange={setServer}
        onCheck={action("Check connection")}
        onConnectStart={action("Start connection")}
        onAdmin={action("Wait for admin")}
        onTargetChange={action("Choose space")}
        onConnect={action("Connect tool")}
        onViewChange={action("Open join prompt")}
        onClose={action("Close join prompt")}
      />
    </FrameWebBase.Provider>
  );
}

export const ConnectToAnotherServer: Story = {
  name: "Connect tools to another server",
  render: () => <CustomServerJoin />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByText("Other ways to connect"));
    await userEvent.click(await page.findByText("Use another server"));
    const input = page.getByRole("textbox", { name: "Server address" });
    await userEvent.clear(input);
    await userEvent.type(input, "team.example");
    for (const name of ["Claude", "Codex"]) {
      await userEvent.click(page.getByRole("combobox", { name: "Tool" }));
      await userEvent.click(page.getByRole("option", { name }));
      await expect(
        page.getByText("Copy the address from that server’s own page."),
      ).toBeVisible();
      await expect(
        page.queryByRole("button", { name: /^Copy/u }),
      ).not.toBeInTheDocument();
    }
  },
};

const claude = joinTools(agentServer).find((tool) => tool.id === "claude-app");

export const AdminLinkCopyRefused: Story = {
  ...ConnectClaude,
  name: "Admin link copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    if (claude?.kind !== "chat")
      throw new Error("Missing the Claude connector.");
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "My company manages Claude" }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "Copy admin link" }),
    );
    await expect(
      await page.findByLabelText("Text to copy by hand"),
    ).toHaveTextContent(claude.adminHref);
    await userEvent.click(page.getByRole("button", { name: "I copied it" }));
    await expect(
      await page.findByText(/Waiting for your admin/u),
    ).toBeVisible();
  },
};

export const AdminLinkAgainCopyRefused: Story = {
  ...WaitingForAdmin,
  name: "Admin link recopy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    if (claude?.kind !== "chat")
      throw new Error("Missing the Claude connector.");
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Copy link again" }),
    );
    await expect(
      await page.findByLabelText("Text to copy by hand"),
    ).toHaveTextContent(claude.adminHref);
    await expect(page.getByText(/Waiting for your admin/u)).toBeVisible();
  },
};

const otherCopy = trackClipboardRefusal();

export const OtherToolAddressCopyRefused: Story = {
  ...ConnectATool,
  name: "Other tool address copy refused",
  beforeEach: otherCopy.beforeEach,
  play: async ({ canvasElement, userEvent }) => {
    const tool = joinTools(agentServer).find(({ id }) => id === "other");
    if (tool?.kind !== "other") throw new Error("Missing the other tool.");
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(page.getByRole("combobox", { name: "Tool" }));
    await userEvent.click(
      await page.findByRole("option", { name: tool.label }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "Copy address" }),
    );
    await expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
      tool.address,
    );
    await expect(page.queryByText(`Waiting for ${tool.label}…`)).toBeNull();
    await expect(otherCopy.writes).toEqual([tool.address]);
  },
};
