import type { Meta, StoryObj } from "@storybook/react-vite";
import { ChevronRight, Plug } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Card } from "../../../primitives/card";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { StateChip } from "../../../primitives/state-chip";
import { Tile } from "../../../primitives/tile";
import {
  createToaster,
  Toast,
  ToastAction,
  ToastRegion,
  type ToastRegionProps,
  ToastTitle,
} from "../../../primitives/toast";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { StatusLabel } from "../../shared/status-label";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { agent, person, world } from "../../story-data/world";
import { HarnessLogo } from "../harness-logo";
import {
  ConnectedToolRow,
  type ConnectedToolRowProps,
} from "./connected-tool-row";
import styles from "./connected-tool-row.stories.module.css";

const meta = {
  title: "Product/Agents/ConnectedToolRow",
  component: ConnectedToolRow,
} satisfies Meta;

export default meta;
type Story = StoryObj;

const harbor = agent("harbor");
const quill = agent("quill");
const tide = agent("tide");
const elena = person("elena");
const priya = person("priya");
if (!harbor || !quill || !tide || !elena || !priya) {
  throw new Error(
    "Connected tools need the agents and people associated with each connection.",
  );
}
const harborMark = {
  name: harbor.name,
  tone: "tint-3",
  harness: harbor.harness,
} as const;
const tideMark = {
  name: tide.name,
  tone: "tint-3",
  harness: tide.harness,
} as const;
const quillMark = {
  name: quill.name,
  tone: "tint-1",
  harness: quill.harness,
} as const;
const currentMachine = "work-laptop";
const longMachine =
  "aleksandra-wisniewska-kowalczyk-macbook-pro-16-inch-2024.local";
const longAgent = "Accounts-Payable-Reconciler-West";
const disconnectedCopy = "Disconnected by you · just now";
const sharedTool = {
  name: "Claude Code",
  machine: currentMachine,
  since: "Oct 2",
  lastUsed: "used now",
  lastUsedDetail: "now",
  shared: {
    label: "shared with Tide",
    description:
      "Harbor and Tide share this Claude Code connection. Harbor also has Claude.",
    agents: [
      { ...harborMark, consequence: "still has Claude" },
      { ...tideMark, consequence: "no other tool" },
    ],
    consequences:
      "Tide can't reach Rowanfield until you reconnect in Claude Code. Harbor stays connected through Claude.",
  },
} satisfies ConnectedToolRowProps;
const retainedTool = {
  name: "Claude",
  since: "Sep 12",
  lastUsed: "used 4 min ago",
  lastUsedDetail: "4 min ago",
} satisfies ConnectedToolRowProps;
const signIns = [
  {
    name: "Codex CLI 0.98",
    since: "Oct 2",
    lastUsed: "used 3 h ago",
    unverified: true,
  },
  {
    name: "Codex CLI 0.97",
    since: "Sep 4",
    lastUsed: "unused 70 d",
    unverified: true,
    note: "Unused tools disconnect after 90 days: this one on Dec 11",
  },
] as const satisfies readonly ConnectedToolRowProps[];

const longSignIns = [
  {
    ...signIns[0],
    name: "Codex CLI 0.98.1-beta+build.20261120.4f2c9e1",
    lastUsed: "used 1 min ago",
  },
  {
    ...signIns[1],
    since: "Aug 24",
    lastUsed: "unused 89 d",
    note: "Unused tools disconnect after 90 days: this one on Nov 22",
  },
];

const phoneViewport = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

function ToolTray({
  children,
  count,
  phone = false,
}: {
  children: ReactNode;
  count: number;
  phone?: boolean;
}) {
  return (
    <Tray>
      <TrayHeader icon={Plug} heading={`Connected tools · ${String(count)}`} />
      <Card className={phone ? styles.phoneCard : undefined}>
        <div className={styles.rows}>{children}</div>
      </Card>
    </Tray>
  );
}

function AgentScreen({
  children,
  shared,
  worst,
}: {
  children: ReactNode;
  shared: boolean;
  worst: boolean;
}) {
  const mark = shared ? harborMark : quillMark;
  const name = !shared && worst ? longAgent : mark.name;
  return (
    <div className={styles.agentScreen}>
      <div className={styles.crumb}>
        <span>My agents</span>
        <Icon icon={ChevronRight} />
        <b>{name}</b>
      </div>
      <div className={styles.agentBody}>
        <div className={styles.heading}>
          <Tile tone={mark.tone} letter={name.slice(0, 1)} size="lg" />
          <div>
            <h2>{name}</h2>
            <div className={styles.harnessLine}>
              <HarnessLogo harness={mark.harness} namedBy={name} />{" "}
              {shared
                ? "your agent in Rowanfield"
                : "Priya’s agent in Rowanfield"}
            </div>
          </div>
        </div>
        <div className={styles.agentStatus}>
          <p className={styles.statusLine}>
            {shared ? (
              <>
                <StatusLabel object="agent" state="waiting-you" />
                <span className={styles.separated}>1 d</span>
              </>
            ) : worst ? (
              <>
                <StatusLabel object="agent" state="blocked" who="T-1284" />
                <span className={styles.separated}>2 h</span>
              </>
            ) : (
              <StatusLabel object="agent" state="idle" since="3 h" />
            )}
          </p>
          <p>
            {shared ? (
              <>
                <span className={styles.key}>{worst ? "T-1284" : "T-41"}</span>{" "}
                {worst
                  ? "Refunds for partner orders shipped outside the EU before the holiday cutoff"
                  : "Refunds batch 3"}{" "}
                · Ops &amp; support
              </>
            ) : worst ? (
              "Ops & support"
            ) : (
              "Crew launch"
            )}
          </p>
        </div>
        {children}
      </div>
    </div>
  );
}

function Toasts({ toaster }: { toaster: ToastRegionProps["toaster"] }) {
  return (
    <ToastRegion toaster={toaster} className={styles.toastRegion}>
      {() => (
        <Toast className={styles.toast}>
          <ToastTitle />
          <ToastAction />
        </Toast>
      )}
    </ToastRegion>
  );
}

function AgentRows({
  shared = false,
  phone = false,
  worst = false,
  initiallyDisconnected = false,
  disabled = false,
}: {
  shared?: boolean;
  phone?: boolean;
  worst?: boolean;
  initiallyDisconnected?: boolean;
  disabled?: boolean;
}) {
  const [off, setOff] = useState<readonly string[]>(
    initiallyDisconnected ? [sharedTool.name] : [],
  );
  const [toaster] = useState(() => createToaster());
  const rows = useRef(new Map<string, HTMLDivElement>());
  const tools = shared
    ? [
        worst
          ? {
              ...sharedTool,
              machine: longMachine,
              shared: {
                ...sharedTool.shared,
                label: "shared with Tide and 40 more",
                description:
                  "Harbor, Tide and 40 more agents share this Claude Code connection. Harbor also has Claude.",
                more: 40,
                consequences:
                  "Tide and 40 more agents can't reach Rowanfield until you reconnect in Claude Code. Harbor stays connected through Claude.",
              },
            }
          : sharedTool,
        retainedTool,
      ]
    : worst
      ? longSignIns
      : signIns;

  const connectedCount = tools.length - off.length;

  function disconnect(name: string) {
    setOff((previous) => [...previous, name]);
    if (shared) {
      toaster(
        phone
          ? `Disconnected ${name}.`
          : `Disconnected ${name}. ${worst ? "Tide and 40 more agents can't reach Rowanfield." : "Tide can't reach Rowanfield."} Harbor still has Claude.`,
      );
      return;
    }
    toaster(`Disconnected ${name}.`, {
      action: {
        label: "Undo",
        onAction: () => {
          setOff((previous) => previous.filter((tool) => tool !== name));
          requestAnimationFrame(() => {
            rows.current
              .get(name)
              ?.querySelector<HTMLButtonElement>(
                'button[data-variant="secondary"]',
              )
              ?.focus({ preventScroll: true });
          });
        },
      },
    });
  }

  const tray = (
    <ToolTray phone={phone} count={connectedCount}>
      {tools.map((tool) => (
        <div
          key={tool.name}
          ref={(element) => {
            if (element) rows.current.set(tool.name, element);
            else rows.current.delete(tool.name);
          }}
        >
          <ConnectedToolRow
            {...tool}
            variant={phone ? "phone" : "by-agent"}
            disconnected={
              off.includes(tool.name) ? disconnectedCopy : undefined
            }
            disabled={disabled}
            onDisconnect={
              tool === retainedTool
                ? undefined
                : () => {
                    disconnect(tool.name);
                  }
            }
          />
        </div>
      ))}
    </ToolTray>
  );

  return (
    <>
      {phone ? (
        <div className={styles.phoneScreen}>
          <PhoneStoryShell
            tab="Me"
            push={{ back: harborMark.name, title: "Connected tools" }}
          >
            <div className={styles.phoneBody}>
              <div className={styles.heading}>
                <Tile tone={harborMark.tone} letter="H" size="md" />
                <div>
                  <b>
                    {harborMark.name}{" "}
                    <HarnessLogo
                      harness={harborMark.harness}
                      namedBy={harborMark.name}
                      presentation="nested"
                    />
                  </b>
                  <p className={styles.harnessLine}>
                    reaches Rowanfield through{" "}
                    {connectedCount === 1 ? "one tool" : "two tools"}
                  </p>
                </div>
              </div>
              {tray}
            </div>
          </PhoneStoryShell>
        </div>
      ) : (
        <AgentScreen shared={shared} worst={worst}>
          {tray}
        </AgentScreen>
      )}
      <Toasts toaster={toaster} />
    </>
  );
}

function WorstCaseRows() {
  const [data, setData] = useState("worst");
  return (
    <div className={styles.worst}>
      <SegmentedControl
        aria-label="State"
        value={data}
        onValueChange={(value) => {
          if (value) setData(value);
        }}
      >
        <SegmentedControlItem value="demo">Demo</SegmentedControlItem>
        <SegmentedControlItem value="worst">Worst case</SegmentedControlItem>
      </SegmentedControl>
      <AgentRows key={`shared-${data}`} shared worst={data === "worst"} />
      <AgentRows key={`agent-${data}`} worst={data === "worst"} />
    </div>
  );
}

export const ByAgent: Story = { render: () => <AgentRows /> };
export const Shared: Story = { render: () => <AgentRows shared /> };
export const ByTool: Story = {
  render: () => (
    <Tray className={styles.byTool}>
      <TrayHeader icon={Plug} heading="Connected tools in Rowanfield" />
      <Card>
        <p className={styles.lead}>
          <b>3 connected tools.</b> One <span>sign-in</span> is going unused.
        </p>
        <div className={styles.rows}>
          <ConnectedToolRow
            variant="by-tool"
            name="Claude Code"
            owner={{ ...elena, shortName: world.me.first }}
            summary="on work-laptop · since Oct 2"
            agents={[harborMark, tideMark].map((person) => ({
              ...person,
              harness: undefined,
            }))}
            lastUsed="used now"
          />
          <ConnectedToolRow
            variant="by-tool"
            name="Claude"
            owner={{ ...elena, shortName: world.me.first }}
            summary="since Sep 12"
            agents={[]}
            lastUsed="used 4 min ago"
          />
          <ConnectedToolRow
            variant="by-tool"
            name="Codex CLI"
            owner={{ ...priya, shortName: "Priya" }}
            summary="2 sign-ins · 0.98 and 0.97"
            agents={[{ ...quillMark, harness: undefined }]}
            lastUsed="used 3 h ago"
            note="1 unused 70 d · disconnects Dec 11"
          />
        </div>
      </Card>
    </Tray>
  ),
};
export const OnPhone: Story = {
  ...phoneViewport,
  render: () => <AgentRows shared phone />,
};
export const Disconnected: Story = {
  render: () => <AgentRows shared initiallyDisconnected />,
};
export const Disabled: Story = { render: () => <AgentRows disabled /> };
export const WorstCase: Story = {
  ...phoneViewport,
  render: () => <WorstCaseRows />,
};
export const SignIn: Story = {
  render: () => (
    <div className={styles.widget}>
      <ConnectedToolRow
        variant="sign-in"
        name="Claude Code"
        agent={{ ...harborMark, sponsorLabel: "you" }}
        machine={currentMachine}
        status={<StateChip tone="on">In use</StateChip>}
        timing="First used Oct 2 · last 1 min ago"
      />
    </div>
  ),
};
