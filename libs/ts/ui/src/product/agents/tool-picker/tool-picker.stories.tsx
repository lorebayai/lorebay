import type { Meta, StoryObj } from "@storybook/react-vite";
import { Copy } from "lucide-react";
import { useId, useState } from "react";
import { within } from "storybook/test";
import {
  PhoneSheet,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "../../../patterns/phone-sheet";
import { Button } from "../../../primitives/button";
import { Input } from "../../../primitives/input";
import { Link } from "../../../primitives/link";
import { Popover, PopoverTrigger } from "../../../primitives/popover";
import {
  examplePluginCommands,
  exampleServerOrigin,
  namespaceMcpAddress,
} from "../../story-data/agent-connection";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { world } from "../../story-data/world";
import {
  ToolConnectionPopover,
  ToolPicker,
  type ToolId,
  type ToolPickerProps,
} from ".";
import styles from "./tool-picker.stories.module.css";

const meta = {
  title: "Product/Agents/ToolPicker",
  component: ToolPicker,
  parameters: { layout: "padded" },
  decorators: [
    (Story, { parameters }) =>
      parameters.layout === "fullscreen" ? (
        <Story />
      ) : (
        <div className={styles.stage}>
          <Story />
        </div>
      ),
  ],
} satisfies Meta<typeof ToolPicker>;

export default meta;
type Story = StoryObj<typeof meta>;

const three = ["claude-app", "claude-code", "codex"] as const;
const eight = [
  ...three,
  "cursor",
  "copilot-cli",
  "gemini-cli",
  "antigravity",
  "other",
] as const;
const phoneViewport = { viewport: { value: "phone", isRotated: false } };

export const FirstVisit: Story = {};
export const LastPick: Story = {
  args: { defaultValue: "claude-app", lastPicked: "claude-app" },
};
export const Connected: Story = { args: { connected: ["claude-code"] } };
export const EightTools: Story = { args: { available: eight } };
export const WorstCase: Story = {
  args: {
    available: eight,
    defaultValue: "gemini-cli",
    connected: ["claude-code", "codex"],
    lastPicked: "gemini-cli",
  },
  globals: phoneViewport,
};
export const Disabled: Story = {
  args: { available: eight, disabledTools: ["cursor", "claude-code"] },
};

function serverOrigin(value: string) {
  const authority = value
    .trim()
    .replace(/^https:\/\//iu, "")
    .replace(/\/$/u, "");
  if (!authority || /[/?#@\\\s]/u.test(authority) || authority.endsWith(":"))
    return undefined;
  const url = URL.parse(`https://${authority}`);
  const hostname =
    /^(?:\[[a-f0-9:.]+\]|[a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)*\.?)$/iu;
  return url && hostname.test(url.hostname) ? url.origin : undefined;
}

function ConnectionExample({
  initialTool,
  organization = world.org,
  available = eight,
  compact,
  defaultOpen,
  disabledTools,
}: {
  initialTool: ToolId;
  organization?: { name: string; slug: string };
  available?: readonly ToolId[];
  compact?: boolean;
  defaultOpen?: boolean;
  disabledTools?: ToolPickerProps["disabledTools"];
}) {
  const [tool, setTool] = useState<ToolId | null>(initialTool);
  const [server, setServer] = useState(new URL(exampleServerOrigin).host);
  const origin = serverOrigin(server);
  const agentAddress = origin
    ? namespaceMcpAddress(origin, organization.slug)
    : "";
  const docs = origin ? new URL("/docs/agents", origin).href : undefined;
  const serverId = useId();
  const serverHint = `${serverId}-hint`;
  const opener = (
    <PopoverTrigger
      className={styles.connectionLink}
      render={<Link render={<button type="button" />} />}
    >
      Connect a tool ›
    </PopoverTrigger>
  );

  return (
    <Popover presentation="popover" defaultOpen={defaultOpen}>
      {compact ? (
        <ToolPicker
          variant="compact"
          available={available}
          value={tool}
          onValueChange={setTool}
          connectAction={opener}
          disabledTools={disabledTools}
        />
      ) : (
        opener
      )}
      <ToolConnectionPopover
        className={styles.connectionSurface}
        organization={organization.name}
        organizationSlug={organization.slug}
        available={available}
        initialTool={tool ?? undefined}
        disabledTools={disabledTools}
        agentAddress={agentAddress}
        commands={
          agentAddress
            ? {
                ...examplePluginCommands(agentAddress),
                cursor: `cursor://anysphere.cursor-deeplink/mcp/install?name=Lorebay&url=${agentAddress}`,
                "copilot-cli": `copilot mcp add lorebay '${agentAddress}'`,
                "gemini-cli": `gemini mcp add --transport http lorebay '${agentAddress}'`,
                antigravity: `agy mcp add lorebay '${agentAddress}'`,
              }
            : {}
        }
        skillHref={docs && `${docs}#skill`}
        signInHref={docs && `${docs}#sign-in`}
        pluginCommandsHref={docs && `${docs}#plugin-commands`}
        advanced={
          available.length > three.length && (
            <div className={styles.serverControl}>
              <label htmlFor={serverId}>Server address</label>
              <Input
                id={serverId}
                value={server}
                aria-invalid={!origin || undefined}
                aria-describedby={origin ? undefined : serverHint}
                onChange={(event) => {
                  setServer(event.currentTarget.value);
                }}
              />
              {!origin && (
                <p id={serverHint}>Enter a server hostname or HTTPS origin.</p>
              )}
            </div>
          )
        }
      />
    </Popover>
  );
}

export const CompactJoinPrompt: Story = {
  render: () => <ConnectionExample initialTool="claude-app" compact />,
};

export const SetupStep: Story = {
  args: {
    variant: "step",
    available: three,
    defaultValue: "claude-app",
    connectAction: <Link href="#connect-a-tool">Connect a tool ›</Link>,
  },
  parameters: { layout: "fullscreen" },
  render: (args) => (
    <div className={styles.stepStage}>
      <ToolPicker {...args} />
    </div>
  ),
};

export const ConnectTools: Story = {
  render: () => <ConnectionExample initialTool="claude-code" defaultOpen />,
};

export const CopyFailed: Story = {
  ...ConnectTools,
  globals: phoneViewport,
  beforeEach: () => {
    const saved = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: () => Promise.reject(new Error("Clipboard denied")),
      },
    });
    return () => {
      if (saved) Object.defineProperty(navigator, "clipboard", saved);
      else Reflect.deleteProperty(navigator, "clipboard");
    };
  },
  play: async ({ canvasElement, userEvent }) => {
    await userEvent.click(
      await within(canvasElement.ownerDocument.body).findByRole("button", {
        name: "Copy the command",
      }),
    );
  },
};

export const ConnectThreeTools: Story = {
  render: () => (
    <ConnectionExample
      initialTool="claude-code"
      available={three}
      defaultOpen
    />
  ),
};

export const ConnectWorstCase: Story = {
  render: () => (
    <ConnectionExample
      initialTool="claude-code"
      organization={world.worstCase.org}
      defaultOpen
    />
  ),
  globals: phoneViewport,
};

export const ConnectDisabled: Story = {
  render: () => (
    <ConnectionExample
      initialTool="claude-code"
      disabledTools={["codex"]}
      defaultOpen
    />
  ),
};

const phoneSpace = world.spaces.find(({ id }) => id === "research");
if (!phoneSpace)
  throw new Error("The phone join prompt needs an example space.");

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
  render: () => (
    <PhoneSheet defaultOpen>
      <div className={styles.phoneScreen}>
        <PhoneStoryShell tab="Me" push={{ back: "Me", title: "My agents" }}>
          <PhoneSheetTrigger
            render={
              <Button className={styles.joinTrigger} leadingIcon={Copy} />
            }
          >
            Copy the join prompt
          </PhoneSheetTrigger>
        </PhoneStoryShell>
      </div>
      <PhoneSheetContent title="Copy the join prompt" context={phoneSpace.name}>
        <ToolPicker variant="phone" defaultValue="claude-app" />
      </PhoneSheetContent>
    </PhoneSheet>
  ),
};
