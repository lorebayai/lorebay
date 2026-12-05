import { world } from "@lorebay/ui/story-data";
import { useState } from "react";
import { action } from "storybook/actions";
import {
  agentServer,
  agentsHref,
  joinTargets,
  joinTools,
} from "../../../sample/people";
import {
  refuseClipboard,
  trackClipboardRefusal,
} from "../../../sample/story-clipboard";
import { JoinFlow, type ToolConnection } from "./join-view";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, waitFor, within } from "storybook/test";
import { PeopleAgentsStory } from "../../../sample/people-agents-story";

const meta = {
  title: "Agents/Join prompt/Join and connect",
  component: PeopleAgentsStory,
  parameters: { layout: "fullscreen" },
  args: { mode: "default" },
} satisfies Meta<typeof PeopleAgentsStory>;
export default meta;

type Story = StoryObj<typeof meta>;
type StoryPlay = NonNullable<Story["play"]>;

const completeSkillForAnotherTool: StoryPlay = async ({
  canvasElement,
  userEvent,
}) => {
  const page = within(canvasElement.ownerDocument.body);
  const skillStep = "Last step: add Lorebay’s skill";
  await userEvent.click(await page.findByRole("button", { name: skillStep }));
  await userEvent.click(page.getByRole("button", { name: "Done" }));
  await expect(page.queryByRole("button", { name: skillStep })).toBeNull();

  await userEvent.click(
    page.getByRole("button", { name: "Connect another tool" }),
  );
  await userEvent.click(page.getByRole("button", { name: /ChatGPT/ }));
  await userEvent.click(page.getByRole("button", { name: "Copy address" }));
  const checkConnection = { name: "Check connection" };
  const manualCopy = { name: "I copied it" };
  await waitFor(async () => {
    await expect(
      page.queryByRole("button", checkConnection) ??
        page.getByRole("button", manualCopy),
    ).toBeInTheDocument();
  });
  const confirmCopy = page.queryByRole("button", manualCopy);
  if (confirmCopy) await userEvent.click(confirmCopy);
  await userEvent.click(await page.findByRole("button", checkConnection));

  await expect(page.getByText("ChatGPT is connected")).toBeVisible();
  const chatGptSkill = page.getByRole("button", { name: skillStep });
  await expect(chatGptSkill).toHaveAttribute("aria-expanded", "false");
  await userEvent.click(chatGptSkill);
  await expect(
    page.getByRole("link", { name: "Get Lorebay’s skill" }),
  ).toHaveAttribute("href", "/help/agents/skill");
};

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

export const ConnectAnotherChatTool: Story = {
  ...story("join-prompt"),
  play: completeSkillForAnotherTool,
};

export const ConnectAnotherChatToolPhone: Story = {
  ...story("join-prompt", true),
  play: completeSkillForAnotherTool,
};

export const ConnectATool: Story = {
  ...story("connect-tool"),
  name: "Connect a tool",
};

export const ConnectAToolPhone: Story = {
  ...story("connect-tool", true),
  name: "Connect a tool on a phone",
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
};

export const ConnectionExpiredPhone: Story = {
  ...story("connect-expired", true),
  name: "Connection expired on a phone",
};

export const WaitingForAdmin: Story = {
  ...story("admin-waiting"),
  name: "Waiting for Admin",
};

export const WaitingForAdminPhone: Story = {
  ...story("admin-waiting", true),
  name: "Waiting for Admin on a phone",
};

export const PromptCopyRefused: Story = {
  ...CopyTheJoinPrompt,
  name: "Join prompt copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const copy = await page.findByRole("button", {
      name: "Copy a prompt for your agent",
    });
    await userEvent.click(copy);
    await expect(
      await page.findByText(
        "Copy the selected prompt, then paste it into a new chat in your tool.",
      ),
    ).toBeVisible();
    await expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
      joinTargets()[0]?.prompt,
    );
  },
};

export const ChatNameCopyRefused: Story = {
  ...ConnectATool,
  name: "Chat connector name copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /Claude app/ }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "Copy name" }),
    );
    const manual = await page.findByLabelText("Text to copy by hand");
    await expect(manual).toHaveTextContent(`Lorebay · ${world.org.name}`);
  },
};

export const ConnectionCopyRefused: Story = {
  ...ConnectATool,
  name: "Connection address copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /Claude app/ }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "Copy address" }),
    );
    const manual = await page.findByLabelText("Text to copy by hand");
    await expect(manual).toHaveTextContent(agentsHref);
    await userEvent.click(page.getByRole("button", { name: "I copied it" }));
    await expect(
      await page.findByRole("button", { name: "Check connection" }),
    ).toBeVisible();
  },
};

function ThreeTools({ view = "connect" }: { view?: "prompt" | "connect" }) {
  const tools = joinTools(agentServer).slice(0, 3);
  const target = joinTargets()[0];
  const [tool, setTool] = useState(tools[1]);
  const [server, setServer] = useState(agentServer);
  const [connection, setConnection] = useState<ToolConnection>("ready");
  if (!target) throw new Error("Missing the Crew join target.");
  return (
    <JoinFlow
      view={view}
      target={target}
      targets={[target]}
      namespace={world.org.name}
      tools={tools}
      tool={tool}
      onToolChange={(id) => {
        setTool(joinTools(server).find((choice) => choice.id === id));
        setConnection("ready");
      }}
      connected={connection === "connected"}
      phone={false}
      offline={false}
      connection={connection}
      server={server}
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

const claude = joinTools(agentServer).find((tool) => tool.id === "claude-app");

export const AdminLinkCopyRefused: Story = {
  ...ConnectATool,
  name: "Admin link copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    if (claude?.kind !== "chat")
      throw new Error("Missing the Claude connector.");
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /Claude app/u }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: /Can’t add connectors/u }),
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

export const CodingCommandCopyRefused: Story = {
  ...ConnectATool,
  name: "Coding command copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const tool = joinTools(agentServer).find(({ id }) => id === "claude-code");
    if (tool?.kind !== "coding")
      throw new Error("Missing the Claude Code command.");
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Copy the command" }),
    );
    await expect(
      await page.findByLabelText("Text to copy by hand"),
    ).toHaveTextContent(tool.command);
    await userEvent.click(page.getByRole("button", { name: "I copied it" }));
    await expect(
      await page.findByRole("button", { name: "Check connection" }),
    ).toBeVisible();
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
    await userEvent.click(
      await page.findByRole("button", { name: tool.label }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "Copy the address" }),
    );
    await expect(
      await page.findByLabelText("Text to copy by hand"),
    ).toHaveTextContent(tool.address);
    const waiting = `Waiting for ${tool.label}…`;
    await expect(page.queryByText(waiting)).toBeNull();
    await userEvent.click(page.getByRole("button", { name: "I copied it" }));
    await expect(await page.findByText(waiting)).toBeVisible();
    await expect(otherCopy.writes).toEqual([tool.address]);
  },
};

const instructionCopy = trackClipboardRefusal();

export const CodingInstructionCopyRefused: Story = {
  name: "Coding instruction copy refused",
  render: () => <ThreeTools view="prompt" />,
  beforeEach: instructionCopy.beforeEach,
  play: async ({ canvasElement, userEvent }) => {
    const tool = joinTools(agentServer).find(({ id }) => id === "claude-code");
    if (tool?.kind !== "coding")
      throw new Error("Missing the Claude Code command.");
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      page.getByText("Copy the join prompt", { exact: true }),
    ).toBeVisible();
    await userEvent.click(
      await page.findByRole("button", { name: "Copy the command" }),
    );
    await expect(
      await page.findByLabelText("Text to copy by hand"),
    ).toHaveTextContent(tool.command);
    const waiting = `Waiting for ${tool.label}…`;
    await expect(page.queryByText(waiting)).toBeNull();
    await userEvent.click(page.getByRole("button", { name: "I copied it" }));
    await expect(await page.findByText(waiting)).toBeVisible();
    await expect(instructionCopy.writes).toEqual([tool.command]);
  },
};
