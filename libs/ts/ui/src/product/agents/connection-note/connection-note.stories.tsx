import type { Meta, StoryObj } from "@storybook/react-vite";
import { Plug } from "lucide-react";
import type { ReactNode } from "react";
import { Breadcrumb } from "../../../patterns/breadcrumb";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Card } from "../../../primitives/card";
import { Kbd } from "../../../primitives/kbd";
import { Tile } from "../../../primitives/tile";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { agent, person, space, world } from "../../story-data/world";
import {
  ConnectedToolRow,
  type ConnectedToolRowProps,
} from "../connected-tool-row";
import { HarnessLogo } from "../harness-logo";
import { ConnectionNote, type ConnectionNoteAction } from "./connection-note";
import styles from "./connection-note.stories.module.css";

const meta = {
  title: "Product/Agents/ConnectionNote",
  component: ConnectionNote,
  parameters: { layout: "padded" },
} satisfies Meta<typeof ConnectionNote>;

export default meta;
type Story = StoryObj;

const harbor = agent("harbor");
const dana = person("dana");
const ops = space("ops");
const crew = space("crew");
if (!harbor || !dana || !ops || !crew)
  throw new Error(
    "Connection notes need the connected agent, a sponsor and the Spaces they use.",
  );

const opsName = ops.name;

const code = {
  name: "Claude Code",
  machine: "work-laptop",
  since: "Oct 2",
  lastUsed: "last used Nov 19",
} as const;
const app = {
  name: "Claude",
  since: "Sep 12",
  lastUsed: "last used Nov 20",
} as const;
const claudeReconnect = {
  kind: "link",
  label: "Reconnect at claude.ai",
  href: "https://claude.ai",
} as const;
const copyMcp = { kind: "copy", command: "/mcp", label: "Copy /mcp" } as const;
const reconnect = {
  kind: "open",
  label: "Reconnect",
  onOpen: () =>
    new Promise<void>((resolve) => window.setTimeout(resolve, 1200)),
} as const;
const northwind = world.worstCase.org;
function openInbox(namespace: string) {
  return {
    kind: "link",
    label: "Open Inbox",
    href: `/inbox?namespace=${namespace}`,
  } as const;
}
const longAgent = "Accounts-Payable-Reconciler-West";
const longCommand =
  "codex mcp login lorebay-northwind-industries-holdings-international";
const phoneViewport = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

function ToolList({
  title = "Connected tools",
  children,
  specimen,
}: {
  title?: string;
  children: ReactNode;
  specimen?: boolean;
}) {
  return (
    <Tray
      className={specimen ? styles.inlineSpecimen : undefined}
      data-specimen={specimen || undefined}
    >
      <TrayHeader icon={Plug} heading={<h2>{title}</h2>} />
      <Card className={styles.tools}>{children}</Card>
    </Tray>
  );
}

function Tool({
  children,
  ...props
}: Extract<ConnectedToolRowProps, { since: string }> & {
  children?: ReactNode;
}) {
  return (
    <div className={styles.tool}>
      <ConnectedToolRow {...props} />
      {children && <div className={styles.adjacent}>{children}</div>}
    </div>
  );
}

export const NeedsSignIn: Story = {
  render: () => (
    <ToolList specimen>
      <Tool {...code}>
        <ConnectionNote
          state="needs-sign-in"
          detail={
            <>
              Reconnect in Claude Code: run <Kbd>/mcp</Kbd>
            </>
          }
          action={copyMcp}
        />
      </Tool>
      <Tool {...app}>
        <ConnectionNote state="needs-sign-in" action={claudeReconnect} />
      </Tool>
    </ToolList>
  ),
};

export const WaitingForAnOk: Story = {
  render: () => (
    <ToolList specimen>
      <Tool {...code} lastUsed="used now">
        <ConnectionNote
          state="waiting"
          detail={
            <>
              asked{" "}
              <span className={styles.person}>
                <Avatar size="xs" aria-hidden="true">
                  <AvatarFallback>{dana.initial}</AvatarFallback>
                </Avatar>{" "}
                Dana
              </span>{" "}
              2 h ago
            </>
          }
        />
      </Tool>
    </ToolList>
  ),
};

export const ReadsOnly: Story = {
  render: () => (
    <ToolList specimen>
      <Tool {...app} lastUsed="used 4 min ago">
        <ConnectionNote
          state="reads-only"
          detail="Viewer in Customer research · set by Customer research"
        />
      </Tool>
    </ToolList>
  ),
};

export const Unused: Story = {
  render: () => (
    <ToolList specimen>
      <Tool name="Codex CLI 0.97" since="Sep 4" lastUsed="last used Sep 12">
        <ConnectionNote
          state="unused"
          unusedFor="70 d"
          detail="disconnects Dec 11 · use it to keep it"
        />
      </Tool>
    </ToolList>
  ),
};

export const Disconnected: Story = {
  render: () => (
    <ToolList specimen>
      <Tool {...app} disconnected="since Sep 12">
        <ConnectionNote
          state="disconnected"
          detail="by you · Nov 12"
          action={reconnect}
        />
      </Tool>
      <Tool {...code} disconnected="since Oct 2">
        <ConnectionNote
          state="disconnected"
          detail="you left Customer research"
        />
      </Tool>
    </ToolList>
  ),
};

function HeldTool({
  action = openInbox(world.org.slug),
}: {
  action?: ConnectionNoteAction;
}) {
  return (
    <ToolList specimen>
      <Tool {...code} lastUsed="last used Nov 20">
        <ConnectionNote
          state="held"
          detail={`Waiting for an OK to join ${opsName}`}
          action={action}
        />
      </Tool>
    </ToolList>
  );
}

export const SpaceApproval: Story = { render: () => <HeldTool /> };

export const Disabled: Story = {
  render: () => {
    const { href, label } = openInbox(world.org.slug);
    return (
      <HeldTool
        action={{
          kind: "open",
          label,
          onOpen: () => {
            window.location.assign(href);
          },
          disabled: true,
        }}
      />
    );
  },
};

export const WorstCase: Story = {
  ...phoneViewport,
  render: () => (
    <ToolList specimen>
      <Tool
        {...code}
        name="Codex CLI 0.98.1-beta+build.20261120.4f2c9e1"
        machine="aleksandra-wisniewska-kowalczyk-macbook-pro-16-inch-2024.local"
      >
        <ConnectionNote
          state="needs-sign-in"
          detail={
            <>
              Reconnect in Codex CLI: run <Kbd>{longCommand}</Kbd>
            </>
          }
          action={{
            kind: "copy",
            command: longCommand,
            label: "Copy the command",
          }}
        />
      </Tool>
      <Tool {...app} lastUsed="used 4 min ago">
        <ConnectionNote
          state="reads-only"
          detail={`Viewer in ${world.worstCase.spaceName} · set by ${world.worstCase.spaceName}`}
        />
      </Tool>
    </ToolList>
  ),
};

function AgentScene({
  name,
  organization,
  spaceName,
  signingIn = false,
}: {
  name: string;
  organization: { name: string; slug: string };
  spaceName: string;
  signingIn?: boolean;
}) {
  const isHarbor = name === harbor?.name;
  const detail = signingIn ? (
    <>
      Its only tool, Claude Code, needs sign-in. Run <Kbd>/mcp</Kbd> in Claude
      Code to reconnect.
    </>
  ) : (
    `${name} asked to join ${spaceName}. A Space lead needs to approve the request.`
  );
  return (
    <section
      className={styles.agentScene}
      data-specimen
      aria-label="Agent view"
    >
      <Breadcrumb
        ancestors={[{ label: "My agents", href: "#my-agents" }]}
        current={name}
        className={styles.breadcrumb}
      />
      <div className={styles.agentBody}>
        <ConnectionNote
          variant="agent"
          state={signingIn ? "needs-sign-in" : "held"}
          title={
            signingIn
              ? `${name} can't reach ${organization.name}`
              : `${name} is waiting to join ${spaceName}`
          }
          detail={detail}
          action={signingIn ? copyMcp : openInbox(organization.slug)}
        />
        <div className={styles.agentHeading}>
          <Tile
            letter={name.slice(0, 1)}
            tone={isHarbor ? "tint-3" : "tint-1"}
            size="lg"
          />
          <div>
            <h2>{name}</h2>
            <div className={styles.harnessLine}>
              <HarnessLogo
                harness={isHarbor ? harbor.harness : "Codex"}
                namedBy={name}
              />{" "}
              your agent in {organization.name}
            </div>
          </div>
        </div>
        <ToolList title="Connected tools · 1">
          <Tool {...code} lastUsed={signingIn ? "needs sign-in" : "held"} />
        </ToolList>
      </div>
    </section>
  );
}

export const AgentBanner: Story = {
  render: () => (
    <AgentScene
      name={harbor.name}
      organization={world.org}
      spaceName={crew.name}
    />
  ),
};

export const AgentNeedsSignIn: Story = {
  render: () => (
    <AgentScene
      name={harbor.name}
      organization={world.org}
      spaceName={crew.name}
      signingIn
    />
  ),
};

export const AgentWorstCase: Story = {
  ...phoneViewport,
  render: () => (
    <AgentScene
      name={longAgent}
      organization={northwind}
      spaceName={world.worstCase.spaceName}
    />
  ),
};

export const OnPhone: Story = {
  ...phoneViewport,
  render: () => (
    <div className={styles.phone} data-specimen>
      <PhoneStoryShell tab="Me" push={{ back: "Me", title: "Connected tools" }}>
        <div className={styles.phoneBody}>
          <p className={styles.lead}>
            2 connected tools. <span>One needs sign-in.</span>
          </p>
          <ToolList title="Your connected tools">
            <Tool {...code} lastUsed="used now" />
            <Tool {...app}>
              <ConnectionNote
                variant="phone"
                state="needs-sign-in"
                action={claudeReconnect}
              />
            </Tool>
          </ToolList>
        </div>
      </PhoneStoryShell>
    </div>
  ),
};
