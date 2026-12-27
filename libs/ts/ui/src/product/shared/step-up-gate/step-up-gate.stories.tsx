import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useRef, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  House,
  Inbox,
  Layers,
  Radio,
  Search,
  UserRound,
} from "lucide-react";
import { sampleProviders } from "../../../blocks/auth/oauth-buttons/oauth-buttons.examples";
import { Logo } from "../../../brand/logo";
import { Icon } from "../../../icon";
import { Badge } from "../../../primitives/badge";
import { Button } from "../../../primitives/button";
import { Tag } from "../../../primitives/tag";
import { Tile } from "../../../primitives/tile";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { HarnessLogo } from "../../agents/harness-logo";
import { agent, person, space, world } from "../../story-data/world";
import { StepUpDecision } from "./step-up-decision";
import {
  StepUpGate,
  type StepUpGateState,
  type StepUpMethod,
} from "./step-up-gate";
import styles from "./step-up-gate.stories.module.css";

type StoryProps = {
  initial?: StepUpGateState | "unlinked";
  method?: StepUpMethod;
  longAccount?: boolean;
  failed?: string;
  relay?: "ask" | "approved";
};

const [primaryProvider, linkedProvider] = sampleProviders;
const accountHolder = person("priya");
if (!primaryProvider || !linkedProvider || !accountHolder) {
  throw new Error(
    "The sign-in stories need two providers and a linked account.",
  );
}
const primaryMethod = {
  kind: "oidc",
  provider: primaryProvider,
} satisfies StepUpMethod;
const linkedMethod = {
  kind: "oidc",
  provider: linkedProvider,
} satisfies StepUpMethod;
const linkedName = linkedProvider.name;
const linkedAccount = accountHolder;
const availableMethods = sampleProviders.map(({ name }) => name).join(", ");
const pageTitle = "Sign-in & security";
const unlinkStatus = `${linkedName} is unlinked`;

const phoneTabs = [
  { icon: House, label: "Home" },
  { icon: Inbox, label: "Inbox" },
  { icon: Radio, label: "Feed" },
  { icon: Layers, label: "Spaces" },
  { icon: UserRound, label: "Me" },
];

function Security({
  initial = "ask",
  method = primaryMethod,
  longAccount,
  failed,
}: StoryProps) {
  const [open, setOpen] = useState(initial !== "unlinked");
  const [state, setState] = useState<StepUpGateState>(
    initial === "unlinked" ? "ask" : initial,
  );
  const [simulateProvider, setSimulateProvider] = useState(false);
  const [unlinked, setUnlinked] = useState(initial === "unlinked");
  const [status, setStatus] = useState("");
  const setting = useRef<HTMLDivElement>(null);
  const account = longAccount ? world.worstCase.long : linkedAccount;
  const name =
    method.kind === "oidc"
      ? method.provider.name
      : method.kind === "platform"
        ? method.name
        : undefined;

  useEffect(() => {
    if (status === unlinkStatus) setting.current?.focus();
  }, [status]);

  useEffect(() => {
    if (!open || state !== "waiting" || !simulateProvider) return;
    const timer = window.setTimeout(() => {
      setState("confirmed");
    }, 2200);
    return () => {
      window.clearTimeout(timer);
    };
  }, [open, state, simulateProvider]);

  return (
    <main className={styles.security}>
      <div className={styles.phoneBar} aria-hidden="true">
        <Tile letter={world.org.initial} tone="inverse" />
        <strong>{world.org.name}</strong>
        <Icon icon={ChevronDown} />
        <Icon icon={Search} size="md" className={styles.search} />
      </div>
      <nav className={styles.breadcrumb} aria-label="Breadcrumb">
        <span>Settings</span>
        <Icon icon={ChevronRight} />
        <span aria-current="page">{pageTitle}</span>
      </nav>
      <div className={styles.settings}>
        <h1>{pageTitle}</h1>
        <div className={styles.setting} ref={setting} tabIndex={-1}>
          <div>
            <b>
              {linkedName} · {unlinked ? "unlinked" : "linked"}
            </b>
          </div>
          {!unlinked && (
            <StepUpGate
              open={open}
              state={state}
              method={method}
              labels={failed ? { failed } : undefined}
              trigger={
                <Button className={styles.trigger}>Unlink {linkedName}</Button>
              }
              account={{
                email: account.email,
                initials: account.initial,
              }}
              reason="Unlinking a sign-in method needs a fresh sign-in. Confirm it's you first."
              confirmation={{
                title: `Unlink ${linkedName}?`,
                cancelLabel: "Keep it linked",
                confirmLabel: `Unlink ${linkedName}`,
              }}
              onOpenChange={(next) => {
                if (next) {
                  setStatus("");
                  setState("ask");
                }
                setOpen(next);
              }}
              onVerify={() => {
                setSimulateProvider(true);
                setState("waiting");
              }}
              onSwitchAccount={() => {
                setStatus(
                  name
                    ? `Choose another account in the ${name} window`
                    : "Choose another account in the sign-in window",
                );
              }}
              onConfirm={() => {
                setUnlinked(true);
                setStatus(unlinkStatus);
              }}
            />
          )}
        </div>
        <div className={styles.setting} data-desktop-only="">
          <div>
            <b>Sign-in methods</b>
            <small>{availableMethods}</small>
          </div>
          <Tag>On</Tag>
        </div>
      </div>
      <div className={styles.phoneTabs} aria-hidden="true">
        {phoneTabs.map(({ icon, label }) => (
          <span key={label} data-current={label === "Me" ? "" : undefined}>
            <Icon icon={icon} size="md" />
            {label}
            {label === "Inbox" && (
              <Badge count={3} className={styles.inboxCount} />
            )}
          </span>
        ))}
      </div>
      <VisuallyHidden role="status">{status}</VisuallyHidden>
    </main>
  );
}

function Relay({ relay }: StoryProps) {
  const [approved, setApproved] = useState(relay === "approved");
  const [status, setStatus] = useState("");
  const request = world.requests.find(({ id }) => id === "r1");
  const scout = request && agent(request.agent);
  const ops = request && space(request.space);
  const goal = world.goals.find(({ key }) => key === "G-6");
  const invoice = world.files.find(({ id }) => id === "tidewater-invoice");
  const payment = request?.payment;
  if (!scout || !ops || !goal || !invoice || !payment) {
    throw new Error(
      "The relay decision needs a payment request and its context.",
    );
  }
  const sponsor = scout.sponsor.split(" ")[0];
  const { payee } = payment;
  const amount = new Intl.NumberFormat("en-US", {
    style: "currency",
    currency: "USD",
  }).format(payment.amount);

  return (
    <div className={styles.relayStage}>
      <StepUpDecision
        brand={<Logo />}
        title={`${request.kind} on ${goal.name} · ${ops.name}`}
        phoneTitle={`${request.kind} · ${ops.name}`}
        source={`Opened from Claude Code · signed in as ${world.me.first}`}
        facts={[
          {
            label: "Pay",
            value: `${payee} · ${amount} · ${invoice.name}`,
          },
          {
            label: "Ask before",
            value: `payments over $1,000 need ${world.me.first}'s approval`,
          },
          {
            label: "Asked by",
            value: (
              <span className={styles.askedBy}>
                {scout.name}{" "}
                <HarnessLogo
                  harness={scout.harness}
                  namedBy={scout.name}
                  presentation="icon"
                  size="row"
                />{" "}
                for {sponsor} · {request.age} ago
              </span>
            ),
          },
          {
            label: `${scout.name} says`,
            value: (
              <blockquote className={styles.quote}>
                <Tile letter={scout.name.charAt(0)} size="sm" tone="tint-2" />
                <p>“{request.q} It matches the purchase order.”</p>
              </blockquote>
            ),
          },
          { label: "Holds up", value: `${goal.name}' October payments` },
        ]}
        approval={{
          label: `Approve ${amount} to ${payee}`,
          phoneLabel: `Approve ${amount}`,
          outcome: `Approved · ${scout.name} pays ${payee} ${amount}`,
        }}
        approved={approved}
        onApprove={() => {
          setApproved(true);
        }}
        onDecline={() => {
          setStatus("Decline asks for a reason next");
        }}
        onClose={() => {
          setStatus("You can close this tab.");
        }}
      />
      <VisuallyHidden role="status">{status}</VisuallyHidden>
    </div>
  );
}

const meta = {
  title: "Product/Shared/StepUpGate",
  parameters: { layout: "fullscreen" },
  render: (args: StoryProps) =>
    args.relay ? <Relay {...args} /> : <Security {...args} />,
} satisfies Meta<StoryProps>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Ask: Story = {};
export const GitHub: Story = { args: { method: linkedMethod } };
export const Password: Story = { args: { method: { kind: "password" } } };
export const Platform: Story = {
  args: { method: { kind: "platform", name: "Acme ID" } },
};
export const Passkey: Story = { args: { method: { kind: "passkey" } } };
export const Waiting: Story = { args: { initial: "waiting" } };
export const WaitingForPassword: Story = {
  args: { initial: "waiting", method: { kind: "password" } },
};
export const WaitingForPlatform: Story = {
  args: { initial: "waiting", method: { kind: "platform", name: "Acme ID" } },
};
export const WaitingForPasskey: Story = {
  args: { initial: "waiting", method: { kind: "passkey" } },
};
export const Failed: Story = { args: { initial: "failed" } };
export const FailedPassword: Story = {
  args: {
    initial: "failed",
    method: { kind: "password" },
    failed: "That password doesn’t match. Nothing was recorded.",
  },
};
export const FailedPlatform: Story = {
  args: { initial: "failed", method: { kind: "platform", name: "Acme ID" } },
};
export const FailedPasskey: Story = {
  args: { initial: "failed", method: { kind: "passkey" } },
};
export const LongProvider: Story = {
  args: {
    method: { kind: "platform", name: world.worstCase.org.name },
  },
};
export const Confirmed: Story = {
  args: { initial: "confirmed" },
  tags: ["rtl"],
};
export const Unlinked: Story = { args: { initial: "unlinked" } };
export const AskOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const PasswordOnPhone: Story = {
  ...Password,
  globals: AskOnPhone.globals,
};
export const PlatformOnPhone: Story = {
  ...Platform,
  globals: AskOnPhone.globals,
};
export const PasskeyOnPhone: Story = {
  ...Passkey,
  globals: AskOnPhone.globals,
};
export const WaitingOnPhone: Story = {
  ...Waiting,
  globals: AskOnPhone.globals,
};
export const FailedOnPhone: Story = {
  ...Failed,
  globals: AskOnPhone.globals,
};
export const LongProviderWaitingOnPhone: Story = {
  args: { ...LongProvider.args, initial: "waiting" },
  globals: AskOnPhone.globals,
};
export const LongAccount: Story = {
  args: { longAccount: true },
  globals: AskOnPhone.globals,
};
export const RelayDecision: Story = { args: { relay: "ask" } };
export const RelayApproved: Story = { args: { relay: "approved" } };
