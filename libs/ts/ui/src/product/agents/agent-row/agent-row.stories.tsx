import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  Bot,
  Check,
  ChevronDown,
  ChevronRight,
  Coins,
  Copy,
  Tag as TagIcon,
  Wrench,
  X,
} from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { expect, fireEvent } from "storybook/test";
import { chineseSample } from "../../story-data/chinese";
import { Icon } from "../../../icon";
import { ConfirmDialog } from "../../../patterns/confirm-dialog";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import { Tile } from "../../../primitives/tile";
import {
  Toast,
  ToastRegion,
  ToastTitle,
  createToaster,
} from "../../../primitives/toast";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { AgentMark } from "../../shared/agent-mark";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { world } from "../../story-data/world";
import { AgentRow, type AgentRowProps } from "./agent-row";
import {
  compactExamples,
  compactWorst,
  copyPrompt,
  joinSpaces,
  roster,
  rosterStates,
} from "./agent-row-story-data";
import styles from "./agent-row-stories.module.css";

const meta = {
  title: "Product/Agents/AgentRow",
  component: AgentRow,
  args: { name: "Harbor", status: { state: "waiting-you" } },
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof AgentRow>;

export default meta;
type Story = StoryObj<typeof meta>;
type RosterAgent = Extract<AgentRowProps, { variant?: "roster" }>;
type StateName = keyof typeof rosterStates;

const spaceIcons = { ops: Wrench, research: Coins, crew: TagIcon };

function Rows({
  heading,
  children,
  tight = false,
}: {
  heading: string;
  children: ReactNode;
  tight?: boolean;
}) {
  return (
    <Tray>
      <TrayHeader icon={Bot} heading={<h2>{heading}</h2>} />
      <Card
        size={tight ? "tight" : undefined}
        className={tight ? styles.compactSheet : styles.sheet}
      >
        {children}
      </Card>
    </Tray>
  );
}

function useStoryToast() {
  const [toaster] = useState(() => createToaster<string>());
  useEffect(
    () => () => {
      toaster.dismiss();
    },
    [toaster],
  );
  return toaster;
}

function Join({
  phone,
  notify,
}: {
  phone?: boolean;
  notify: (message: string) => void;
}) {
  async function copy(space: string) {
    try {
      await copyPrompt(`Join the ${space} space in Rowanfield on Lorebay.`);
      notify(`Copied the join prompt for ${space}. Paste it into a new chat.`);
    } catch {
      notify("Could not copy the join prompt.");
    }
  }
  if (phone)
    return (
      <Button
        size="touch"
        className={styles.joinButton}
        leadingIcon={Copy}
        onClick={() => {
          void copy("Customer research");
        }}
      >
        Copy the join prompt
      </Button>
    );
  return (
    <Menu>
      <MenuTrigger
        render={
          <Button trailingIcon={ChevronDown}>Copy the join prompt</Button>
        }
      />
      <MenuContent align="end">
        <MenuGroup>
          <MenuGroupLabel>Copy the join prompt for</MenuGroupLabel>
          {joinSpaces.map(({ id, name, tone }) => (
            <MenuItem
              key={id}
              onSelect={() => {
                void copy(name);
              }}
            >
              <Tile
                icon={spaceIcons[id as keyof typeof spaceIcons]}
                tone={tone}
                size="sm"
              />
              {name}
            </MenuItem>
          ))}
        </MenuGroup>
      </MenuContent>
    </Menu>
  );
}

function RosterPreview({ example }: { example?: StateName }) {
  const items: readonly RosterAgent[] = example
    ? [rosterStates[example]]
    : roster;
  const [working, setWorking] = useState<string[]>([]);
  const [leaving, setLeaving] = useState<string>();
  const [disconnected, setDisconnected] = useState<string[]>([]);
  const [confirmation, setConfirmation] = useState<RosterAgent>();
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [copiedStop, setCopiedStop] = useState(false);
  const [focusNext, setFocusNext] = useState<{
    name: string;
    disconnected: boolean;
  }>();
  const stage = useRef<HTMLDivElement>(null);
  const disconnectTimer = useRef<number | undefined>(undefined);
  const copyTimer = useRef<number | undefined>(undefined);
  const toaster = useStoryToast();
  const connected = items.filter(({ name }) => !disconnected.includes(name));
  const waiting = connected.filter(
    ({ status, name }) =>
      status.state === "waiting-you" && !working.includes(name),
  ).length;
  const waitingText =
    waiting === 0
      ? "Nothing waits on you."
      : waiting === 1
        ? "One waits on you."
        : "Both wait on you.";

  useEffect(
    () => () => {
      window.clearTimeout(disconnectTimer.current);
      window.clearTimeout(copyTimer.current);
    },
    [],
  );

  useEffect(() => {
    if (!focusNext) return;
    const action = focusNext.disconnected ? "restore" : "more";
    const control = stage.current?.querySelector<HTMLElement>(
      `[data-agent-row="${CSS.escape(focusNext.name)}"] [data-agent-action="${action}"]`,
    );
    control?.focus({ preventScroll: true });
  }, [focusNext]);

  async function copy(name: string, type: "stop" | "rename", dialog?: boolean) {
    try {
      await copyPrompt(
        type === "stop"
          ? `Stop ${name}’s current work in Rowanfield and report where it stopped.`
          : `What would you like to rename ${name} to in Rowanfield?`,
      );
      if (dialog) {
        setCopiedStop(true);
        window.clearTimeout(copyTimer.current);
        copyTimer.current = window.setTimeout(() => {
          setCopiedStop(false);
        }, 1600);
      } else {
        toaster(`Copied a ${type} prompt. Paste it into the agent's chat.`);
      }
    } catch {
      toaster(`Could not copy the ${type} prompt.`);
    }
  }

  function disconnect(name: string) {
    const finish = () => {
      setDisconnected((current) => [...current, name]);
      setLeaving(undefined);
      setFocusNext({ name, disconnected: true });
    };
    toaster(`Disconnected ${name} from Rowanfield.`);
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      finish();
    } else {
      setLeaving(name);
      disconnectTimer.current = window.setTimeout(finish, 260);
    }
  }

  const name = confirmation?.name;
  const task = confirmation?.task;
  const question =
    confirmation?.decision?.kind === "ask"
      ? confirmation.decision.question
      : undefined;
  const doing = task && (
    <>
      {task.key && (
        <>
          <span className={styles.mono}>{task.key}</span>{" "}
        </>
      )}
      {task.title}
    </>
  );
  const peer = roster.find(
    (item) => item.name !== name && item.harness === confirmation?.harness,
  );
  const rows = (
    <Rows
      heading={example ? "One row, every state" : "Your agents in Rowanfield"}
    >
      <div className={styles.rows}>
        {connected.map((item) => {
          const { name, decision } = item;
          const handleDecision =
            decision?.kind === "ask"
              ? {
                  ...decision,
                  onAnswer: () => {
                    setWorking((current) => [...current, name]);
                  },
                }
              : decision;
          return (
            <AgentRow
              key={name}
              data-agent-row={name}
              {...item}
              status={
                working.includes(name) ? { state: "working" } : item.status
              }
              age={working.includes(name) ? "now" : item.age}
              decision={handleDecision}
              leaving={leaving === name}
              actions={{
                onCopyStop: () => {
                  void copy(name, "stop");
                },
                onCopyRename: () => {
                  void copy(name, "rename");
                },
                onDisconnect: () => {
                  setCopiedStop(false);
                  setConfirmation(item);
                  setConfirmOpen(true);
                },
              }}
            />
          );
        })}
      </div>
      {disconnected.length > 0 && (
        <div className={styles.disconnected}>
          <p>Disconnected in the last 30 days · {disconnected.length}</p>
          {items
            .filter((item) => disconnected.includes(item.name))
            .map((item) => (
              <div
                className={styles.disconnectedRow}
                key={item.name}
                data-agent-row={item.name}
              >
                <AgentMark
                  name={item.name}
                  tone={item.tone}
                  harness={item.harness}
                />
                <span>by you · just now</span>
                <Button
                  size="sm"
                  data-agent-action="restore"
                  onClick={() => {
                    setDisconnected((current) =>
                      current.filter((name) => name !== item.name),
                    );
                    setFocusNext({ name: item.name, disconnected: false });
                  }}
                >
                  Bring {item.name} back
                </Button>
              </div>
            ))}
        </div>
      )}
    </Rows>
  );

  return (
    <div ref={stage} className={styles.rosterHost}>
      {example ? (
        rows
      ) : (
        <div className={styles.pane}>
          <div className={styles.crumb}>
            {world.me.first} <Icon icon={ChevronRight} />{" "}
            <strong>My agents</strong>
          </div>
          <div className={styles.body}>
            <div className={styles.heading}>
              <div className={styles.title}>
                <h1>My agents</h1>
                <p>
                  {connected.length}{" "}
                  {connected.length === 1 ? "agent" : "agents"}.{" "}
                  <span>{waitingText}</span>
                </p>
              </div>
              <Join notify={toaster} />
            </div>
            {rows}
          </div>
        </div>
      )}
      {confirmation && (
        <ConfirmDialog
          tone="danger"
          open={confirmOpen}
          onOpenChange={setConfirmOpen}
          onOpenChangeComplete={(open) => {
            if (
              open ||
              !name ||
              leaving === name ||
              disconnected.includes(name)
            )
              return;
            setFocusNext({ name, disconnected: false });
          }}
          title={`Disconnect ${confirmation.name} from Rowanfield?`}
          description={
            question && task ? (
              <>
                {name} waits on you in {doing}
                {confirmation.space && `, in ${confirmation.space}`}. Stopping
                happens in {name}'s own chat.
              </>
            ) : (
              <>Stopping happens in {name}'s own chat.</>
            )
          }
          consequences={
            <>
              <Button
                className={styles.stopCopy}
                leadingIcon={Copy}
                successful={copiedStop}
                successLabel="Copied"
                onClick={() => {
                  void copy(confirmation.name, "stop", true);
                }}
              >
                Copy a stop prompt for {name}
              </Button>

              <div className={styles.consequences}>
                <p>If you disconnect now</p>
                <ul>
                  {task && (
                    <li>
                      <Icon icon={X} />
                      <span>{doing} loses its agent</span>
                    </li>
                  )}
                  {question && (
                    <li>
                      <Icon icon={X} />
                      <span>
                        1 request withdrawn: <q>{question}</q>
                      </span>
                    </li>
                  )}
                  {peer && (
                    <li>
                      <Icon icon={Check} />
                      <span>Claude Code keeps working for {peer.name}</span>
                    </li>
                  )}
                  {!task && !question && (
                    <li>
                      <Icon icon={X} />
                      <span>{name} loses its connection to Rowanfield</span>
                    </li>
                  )}
                </ul>
              </div>
            </>
          }
          cancelLabel={`Keep ${confirmation.name}`}
          confirmLabel={`Disconnect ${confirmation.name} now`}
          onConfirm={() => {
            disconnect(confirmation.name);
          }}
        >
          <p className={styles.afterDisconnect}>
            To bring {name} back, paste a join prompt into its chat.
          </p>
        </ConfirmDialog>
      )}
      <ToastRegion toaster={toaster}>
        {() => (
          <Toast>
            <ToastTitle />
          </Toast>
        )}
      </ToastRegion>
    </div>
  );
}

function StatePicker() {
  const [example, setExample] = useState<StateName>("Waiting on you");
  return (
    <div className={styles.picker}>
      <div className={styles.switches} role="group" aria-label="State">
        <span>State</span>
        {(Object.keys(rosterStates) as StateName[]).map((next) => (
          <Button
            key={next}
            size="sm"
            aria-pressed={example === next}
            onClick={() => {
              setExample(next);
            }}
          >
            {next}
          </Button>
        ))}
      </div>
      <RosterPreview example={example} key={example} />
    </div>
  );
}

function CompactPreview({ initialWorst = false }: { initialWorst?: boolean }) {
  const [worst, setWorst] = useState(initialWorst);
  return (
    <div className={styles.compactHost}>
      <div className={styles.switches} role="group" aria-label="State">
        <span>State</span>
        <Button
          size="sm"
          aria-pressed={!worst}
          onClick={() => {
            setWorst(false);
          }}
        >
          Demo
        </Button>
        <Button
          size="sm"
          aria-pressed={worst}
          onClick={() => {
            setWorst(true);
          }}
        >
          Worst case
        </Button>
      </div>
      <Rows heading="Agents" tight>
        <ul className={styles.rows}>
          {(worst ? compactWorst : compactExamples).map((item) => (
            <AgentRow key={item.name} variant="compact" {...item} />
          ))}
        </ul>
      </Rows>
    </div>
  );
}

function PhonePreview() {
  const toaster = useStoryToast();
  return (
    <div className={styles.phoneFrame}>
      <PhoneStoryShell tab="Me" push={{ back: "Me", title: "My agents" }}>
        <div className={styles.phoneBody}>
          <Join phone notify={toaster} />
          <Rows heading="Your agents in Rowanfield">
            <div className={styles.rows}>
              {roster.map(
                ({
                  name,
                  harness,
                  tone,
                  status,
                  age,
                  task,
                  space,
                  decision,
                  activity,
                }) => (
                  <AgentRow
                    key={name}
                    variant="phone"
                    {...{
                      name,
                      harness,
                      tone,
                      status,
                      age,
                      task,
                      space,
                      decision,
                      activity,
                    }}
                    openLabel={`Open ${name}, Claude Code`}
                    onOpen={() => {
                      toaster(`Opened ${name}`);
                    }}
                  />
                ),
              )}
            </div>
          </Rows>
        </div>
      </PhoneStoryShell>
      <ToastRegion toaster={toaster}>
        {() => (
          <Toast>
            <ToastTitle />
          </Toast>
        )}
      </ToastRegion>
    </div>
  );
}

const phoneViewport = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Roster: Story = { render: () => <RosterPreview /> };
export const RosterStates: Story = { render: () => <StatePicker /> };
export const WaitingOnYou: Story = {
  render: () => <RosterPreview example="Waiting on you" />,
};
export const Failed: Story = {
  render: () => <RosterPreview example="Failed" />,
};
export const Quiet: Story = { render: () => <RosterPreview example="Quiet" /> };
export const WaitingOnMiles: Story = {
  name: "Waiting on Miles",
  render: () => <RosterPreview example="Waiting on Miles" />,
};
export const Blocked: Story = {
  render: () => <RosterPreview example="Blocked" />,
};
export const Working: Story = {
  render: () => <RosterPreview example="Working" />,
};
export const Idle: Story = { render: () => <RosterPreview example="Idle" /> };
export const Sample: Story = {
  render: () => <RosterPreview example="Sample" />,
};
export const NoSpaceYet: Story = {
  render: () => <RosterPreview example="No space yet" />,
};
export const WorstCase: Story = {
  ...phoneViewport,
  render: () => <RosterPreview example="Worst case" />,
};
export const Compact: Story = { render: () => <CompactPreview /> };
export const CompactWorstCase: Story = {
  ...phoneViewport,
  render: () => <CompactPreview initialWorst />,
};
export const Phone: Story = {
  ...phoneViewport,
  render: () => <PhonePreview />,
};
export const Disabled: Story = {
  render: () => {
    const row = rosterStates["Waiting on you"];
    return (
      <div className={styles.rosterHost}>
        <Rows heading="Your agents in Rowanfield">
          <AgentRow
            {...row}
            decision={
              row.decision?.kind === "ask"
                ? {
                    ...row.decision,
                    options: row.decision.options.map((option) => ({
                      ...option,
                      disabled: true,
                    })),
                    allowCustom: false,
                  }
                : undefined
            }
          />
        </Rows>
      </div>
    );
  },
};

function ChangingRequestExample() {
  const [current, setCurrent] = useState<"first" | "second" | "none">("first");
  const [showAge, setShowAge] = useState(false);
  const [submitted, setSubmitted] = useState<string[]>([]);
  const harbor = rosterStates["Waiting on you"];
  const decision =
    current === "first" && harbor.decision?.kind === "ask"
      ? harbor.decision
      : {
          kind: "ask" as const,
          id: "refund-order-4822",
          question: "Refund shipping for order #4822?",
          options: [{ label: "Refund shipping" }, { label: "Keep shipping" }],
        };

  return (
    <div className={styles.picker}>
      <div
        className={styles.switches}
        role="group"
        aria-label="Harbor's request"
      >
        <Button
          onClick={() => {
            setCurrent("first");
          }}
        >
          Order #4821
        </Button>
        <Button
          onClick={() => {
            setCurrent("second");
          }}
        >
          Order #4822
        </Button>
        <Button
          onClick={() => {
            setCurrent("none");
          }}
        >
          Clear request
        </Button>
        <Button
          onClick={() => {
            setShowAge((value) => !value);
          }}
        >
          Toggle status age
        </Button>
      </div>
      <Rows heading="Your agents in Rowanfield">
        <AgentRow
          {...harbor}
          status={{ state: current === "none" ? "idle" : "waiting-you" }}
          age={showAge ? harbor.age : undefined}
          decision={
            current === "none"
              ? undefined
              : {
                  ...decision,
                  onAnswer: ({ text }) => {
                    setSubmitted((answers) => [...answers, text]);
                  },
                }
          }
        />
      </Rows>
      <p role="status">
        {submitted.length
          ? `Answers sent: ${submitted.join(", ")}`
          : "No answers sent"}
      </p>
    </div>
  );
}

export const ChangingRequest: Story = {
  render: () => <ChangingRequestExample />,
};

export const ComposingAnAnswer: Story = {
  render: () => <ChangingRequestExample />,
  async play({ canvas, userEvent }) {
    const write = canvas.getByRole("button", { name: "Write another answer" });
    await userEvent.click(write);
    const reply = canvas.getByRole("textbox", {
      name: /Tell .* what to do instead/u,
    });
    await userEvent.type(reply, chineseSample.reply);
    await fireEvent.keyDown(reply, { key: "Escape", isComposing: true });
    await expect(reply).toHaveValue(chineseSample.reply);
    await userEvent.keyboard("{Escape}");
    await expect(
      canvas.getByRole("button", { name: "Write another answer" }),
    ).toHaveFocus();
  },
};
