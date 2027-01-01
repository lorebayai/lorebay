import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { ChevronRight } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { expect, within } from "storybook/test";
import { Icon } from "../../icon";
import { Banner } from "../../patterns/banner";
import { CopyField } from "../../patterns/copy-field";
import { Steps, type StepState } from "../../patterns/steps";
import styles from "../../patterns/steps/steps-stories.module.css";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { CopyButton } from "../../primitives/copy-button";
import { Link } from "../../primitives/link";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
} from "../../primitives/select";
import { Tray } from "../../primitives/tray";
import { HarnessLogo } from "../agents/harness-logo";
import { ManualCopy } from "../shared/manual-copy";
import {
  exampleServerOrigin,
  namespaceMcpAddress,
} from "../story-data/agent-connection";
import {
  exampleAgentJoinPrompt,
  exampleConnectMessage,
  exampleJoinCodes,
} from "../story-data/agent-join-prompt";
import { EnlargedText } from "../story-data/enlarged-text";
import { rightToLeft } from "../story-data/right-to-left";
import { agent, space, world } from "../story-data/world";

const research = space("research");
if (!research) throw new Error("The join steps require their sample space.");
const spaceName = research.name;
const harbor = agent("harbor");
const connectorName = `Lorebay · ${world.org.slug}`;
const joinedMessage = `${harbor?.name ?? "Harbor"} joined ${spaceName}.`;
const address = namespaceMcpAddress(exampleServerOrigin, world.org.slug);
const message = (tool: "claude-code" | "codex") =>
  exampleConnectMessage(
    tool,
    { name: spaceName, slug: research.id },
    world.org,
    exampleJoinCodes.research,
  );
const messages = {
  "claude-code": message("claude-code"),
  codex: message("codex"),
};
const prompt = exampleAgentJoinPrompt(
  { name: spaceName, slug: research.id },
  world.org,
  exampleJoinCodes.research,
);

const tools = {
  "claude-app": { name: "Claude", kind: "Chat app" },
  "claude-code": { name: "Claude Code", kind: "Coding tool" },
  codex: { name: "Codex", kind: "Coding tool" },
};
type Tool = keyof typeof tools;
const toolIds = ["claude-app", "claude-code", "codex"] satisfies Tool[];

type JoinState = "start" | "connected" | "waiting" | "joined";

function ToolPicker({
  tool,
  onChange,
}: {
  tool: Tool;
  onChange: (tool: Tool) => void;
}) {
  const label = useId();
  return (
    <div className={styles.picker}>
      <span id={label} className={styles.pickerLabel}>
        Where do you use agents?
      </span>
      <RadioGroup<Tool>
        aria-labelledby={label}
        className={styles.options}
        value={tool}
        onValueChange={(value) => {
          if (value !== null) onChange(value);
        }}
      >
        {toolIds.map((id) => {
          const { name, kind } = tools[id];
          return (
            <Radio
              key={id}
              value={id}
              aria-label={`${kind}: ${name}`}
              className={styles.option}
            >
              <span className={styles.radioMark} aria-hidden="true">
                <RadioIndicator className={styles.radioDot} />
              </span>
              <HarnessLogo harness={id} presentation="named" size="header" />
            </Radio>
          );
        })}
      </RadioGroup>
    </div>
  );
}

function StepCopy({
  value,
  label,
  manualLabel,
  primary,
  disabled,
  focusCopy,
  onCopied,
}: {
  value: string;
  label: string;
  manualLabel: string;
  primary?: boolean;
  disabled?: boolean;
  focusCopy?: boolean;
  onCopied?: () => void;
}) {
  const [failed, setFailed] = useState(false);
  const [manualAttempt, setManualAttempt] = useState(0);
  const action = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (focusCopy) action.current?.focus({ preventScroll: true });
  }, [focusCopy]);

  const manual = (
    <ManualCopy key={manualAttempt} value={value} label={manualLabel} />
  );

  return (
    <>
      <CopyButton
        ref={action}
        className={styles.action}
        text={value}
        label={label}
        variant={primary ? "primary" : undefined}
        disabled={disabled}
        persistFailure
        failureAnnouncement=""
        onClick={() => {
          setFailed(false);
        }}
        onResult={(result) => {
          if (result === "failed") setManualAttempt((attempt) => attempt + 1);
          setFailed(result === "failed");
          if (result === "copied") onCopied?.();
        }}
      />
      {failed &&
        (onCopied ? (
          <div
            onCopy={(event) => {
              const { currentTarget, nativeEvent } = event;
              const { clipboardData } = nativeEvent;
              const selection = currentTarget.ownerDocument.getSelection();
              if (
                !nativeEvent.isTrusted ||
                !clipboardData ||
                !selection ||
                !currentTarget.contains(selection.anchorNode) ||
                !currentTarget.contains(selection.focusNode) ||
                selection.toString() !== value
              )
                return;

              // Advancing removes the selected text before the default copy action.
              clipboardData.setData("text/plain", value);
              event.preventDefault();
              onCopied();
            }}
          >
            {manual}
          </div>
        ) : (
          manual
        ))}
    </>
  );
}

function JoinSteps({ state, phone }: { state: JoinState; phone: boolean }) {
  const [tool, setTool] = useState<Tool>(() =>
    state === "waiting"
      ? "claude-app"
      : (toolIds.find((id) => tools[id].name === harbor?.vendor) ??
        "claude-code"),
  );
  const [adminStep, setAdminStep] = useState<"connect" | "share" | "waiting">(
    state === "waiting" ? "waiting" : "connect",
  );
  const sharing = adminStep === "share";
  const guide =
    tool === "claude-app"
      ? `${exampleServerOrigin}/auth/connector/${tool}?namespace=${world.org.slug}`
      : undefined;
  const connect: StepState =
    state === "start" || state === "waiting" ? "current" : "done";
  const join: StepState =
    state === "connected" ? "current" : state === "joined" ? "done" : "pending";

  const sheet = (
    <Card className={styles.sheet}>
      {state === "joined" && (
        <Banner tone="success" titleElement="span" title={joinedMessage} />
      )}
      <h2 className={styles.sheetTitle}>Copy the join prompt · {spaceName}</h2>
      <Steps
        steps={[
          {
            id: "connect",
            state: connect,
            title: "Connect your tool",
            status: connect === "done" ? "· done" : undefined,
            children:
              connect === "done" ? (
                <p className={styles.connected}>
                  <HarnessLogo harness={tool} presentation="named" /> is
                  connected
                </p>
              ) : (
                <>
                  <ToolPicker
                    tool={tool}
                    onChange={(next) => {
                      setTool(next);
                      setAdminStep("connect");
                    }}
                  />
                  {guide && adminStep !== "connect" ? (
                    <div className={styles.wait}>
                      {sharing ? (
                        <span>
                          Your workspace admin adds connectors in Claude. Send
                          them this link.
                        </span>
                      ) : (
                        <>
                          <span>
                            <strong>Waiting for your admin</strong> · when it's
                            added, choose Connect in Claude
                          </span>
                          <span className={styles.mono}>
                            Settings › Connectors › Lorebay › Connect
                          </span>
                        </>
                      )}
                      <StepCopy
                        key={adminStep}
                        value={guide}
                        label={sharing ? "Copy link" : "Copy link again"}
                        manualLabel="Link to copy by hand"
                        focusCopy
                        onCopied={
                          sharing
                            ? () => {
                                setAdminStep("waiting");
                              }
                            : undefined
                        }
                      />
                    </div>
                  ) : tool === "claude-app" ? (
                    <div className={styles.instructions}>
                      <div>
                        <strong>Open</strong>
                        <span className={styles.path}>
                          Settings › Connectors › Add custom
                        </span>
                      </div>
                      <div>
                        <strong>Then</strong>
                        <span>
                          Paste the name and address, Add, then Connect
                        </span>
                      </div>
                    </div>
                  ) : (
                    <div className={styles.instructions}>
                      <StepCopy
                        key={tool}
                        value={messages[tool]}
                        label="Copy the message"
                        manualLabel="Message to copy by hand"
                      />
                      <span>Paste it into {tools[tool].name}.</span>
                    </div>
                  )}
                  {adminStep === "connect" && (
                    <dl className={styles.facts}>
                      {tool === "claude-app" && (
                        <div>
                          <dt>Name</dt>
                          <dd>
                            <CopyField
                              variant="fact"
                              mono
                              value={connectorName}
                              copyLabel="Copy name"
                            />
                          </dd>
                        </div>
                      )}
                      <div>
                        <dt>Address</dt>
                        <dd>
                          <CopyField
                            variant="fact"
                            mono
                            value={address}
                            copyLabel="Copy address"
                          />
                        </dd>
                      </div>
                    </dl>
                  )}
                  {guide && adminStep !== "waiting" && (
                    <Link
                      className={styles.help}
                      render={<button type="button" />}
                      onClick={() => {
                        setAdminStep(sharing ? "connect" : "share");
                      }}
                    >
                      {sharing
                        ? "I can add connectors"
                        : "Can't add connectors?"}{" "}
                      <Icon icon={ChevronRight} />
                    </Link>
                  )}
                </>
              ),
          },
          {
            id: "join",
            state: join,
            title: "Paste the join prompt into a new chat",
            status: join === "done" ? "· done" : undefined,
            children: join !== "done" && (
              <>
                <StepCopy
                  value={prompt}
                  label="Copy the join prompt"
                  manualLabel="Join prompt to copy by hand"
                  primary
                  disabled={join !== "current"}
                />
                {join === "pending" && (
                  <p className={styles.reason}>Connect your tool first.</p>
                )}
              </>
            ),
          },
        ]}
      />
    </Card>
  );

  return (
    <div className={styles.stage}>
      <div className={styles.stepsFrame} data-phone={phone || undefined}>
        {phone ? sheet : <Tray className={styles.tray}>{sheet}</Tray>}
      </div>
    </div>
  );
}

type CompositionProps = {
  state: JoinState;
  phone: boolean;
};

function Example({ state, phone }: CompositionProps) {
  return <JoinSteps key={state} state={state} phone={phone} />;
}

const meta = {
  title: "Product/Compositions/Steps",
  component: Example,
  args: { state: "start", phone: false },
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof Example>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Start: Story = {};
export const Connected: Story = { args: { state: "connected" } };
export const WaitingForYourAdmin: Story = { args: { state: "waiting" } };
export const CopyFailed: Story = {
  ...Connected,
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
      await within(canvasElement).findByRole("button", {
        name: /^Copy the join prompt$/u,
      }),
    );
  },
};
export const Joined: Story = { args: { state: "joined" } };
export const Phone: Story = {
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const connectSpaces = ["crew", "research"] as const;
const connectTools = ["codex", "claude-code"] as const;
type ConnectSpace = (typeof connectSpaces)[number];
type ConnectTool = (typeof connectTools)[number];
const spaceChoices = connectSpaces.map((value) => ({
  value,
  label: space(value)?.name ?? world.org.name,
}));
const toolChoices = connectTools.map((value) => ({
  value,
  label: tools[value].name,
}));

function ConnectTitle({
  phone = false,
  open = false,
  long = false,
  working = false,
  refused = false,
  arabic = false,
  oneSpace = false,
}: {
  phone?: boolean;
  open?: boolean;
  long?: boolean;
  working?: boolean;
  refused?: boolean;
  arabic?: boolean;
  oneSpace?: boolean;
}) {
  const [tool, setTool] = useState<ConnectTool>("codex");
  const [reading, setReading] = useState(false);
  const [place, setPlace] = useState<ConnectSpace>(long ? "research" : "crew");
  const messageId = useId();
  const places: typeof spaceChoices = arabic
    ? [
        { value: "crew", label: rightToLeft.titles.short },
        { value: "research", label: rightToLeft.titles.long },
      ]
    : spaceChoices;
  const target = oneSpace ? "research" : place;
  const placeLabel =
    places.find(({ value }) => value === target)?.label ?? world.org.name;
  const text = exampleConnectMessage(
    tool,
    { name: placeLabel, slug: target },
    world.org,
    exampleJoinCodes[target],
  );
  const title = arabic
    ? `اربط ${tools[tool].name} بمساحة ${placeLabel}`
    : `Connect ${tools[tool].name} to ${placeLabel}`;

  return (
    <main className={styles.connectStage}>
      <Card className={styles.connectSheet} data-phone={phone || undefined}>
        <h1 className={styles.connectTitle} aria-label={title}>
          {arabic ? "اربط" : "Connect"}{" "}
          <Select<ConnectTool>
            value={tool}
            items={toolChoices}
            presentation={phone ? "sheet" : "popover"}
            onValueChange={(value) => {
              if (value != null) setTool(value);
            }}
          >
            <SelectTrigger
              variant="title"
              aria-label={arabic ? "الأداة" : "Tool"}
              leading={
                <HarnessLogo
                  harness={tool}
                  presentation="nested"
                  namedBy={tools[tool].name}
                  className={styles.connectTool}
                />
              }
            />
            <SelectContent sheetTitle={arabic ? "الأداة" : "Tool"}>
              <SelectList>
                {toolChoices.map((choice) => (
                  <SelectItem key={choice.value} {...choice} />
                ))}
              </SelectList>
            </SelectContent>
          </Select>
          <br />
          {arabic ? "بمساحة" : "to"}{" "}
          {oneSpace ? (
            research?.name
          ) : (
            <Select<ConnectSpace>
              value={place}
              items={places}
              onValueChange={(value) => {
                if (value != null) setPlace(value);
              }}
              defaultOpen={open}
              presentation={phone ? "sheet" : "popover"}
            >
              <SelectTrigger
                variant="title"
                aria-label={arabic ? "المساحة" : "Space"}
              />
              <SelectContent wrap sheetTitle={arabic ? "المساحة" : "Space"}>
                <SelectList>
                  {places.map((choice) => (
                    <SelectItem key={choice.value} {...choice} />
                  ))}
                </SelectList>
              </SelectContent>
            </Select>
          )}
        </h1>
        <Steps
          steps={[
            {
              id: "copy",
              state: "current",
              title: arabic
                ? "انسخ الرسالة"
                : long
                  ? "Copy the connection message for your agent before opening a new conversation"
                  : "Copy the message",
              children: working ? (
                <Button size="answer" loading>
                  {arabic ? "نسخ" : "Copy"}
                </Button>
              ) : (
                <>
                  <div className={styles.connectActions}>
                    <CopyButton
                      className={styles.connectCopy}
                      size="answer"
                      variant="primary"
                      hideIcon
                      label={arabic ? "نسخ" : "Copy"}
                      text={text}
                      onResult={(result) => {
                        if (result === "failed") setReading(true);
                      }}
                    />
                    <Link
                      className={styles.connectRead}
                      variant="place"
                      render={<button type="button" />}
                      aria-expanded={reading}
                      aria-controls={messageId}
                      onClick={() => {
                        setReading(!reading);
                      }}
                    >
                      {arabic ? "اقرأ الرسالة" : "Read the message"}
                    </Link>
                  </div>
                  <pre
                    id={messageId}
                    hidden={!reading}
                    className={styles.connectMessage}
                    dir="ltr"
                  >
                    {text}
                  </pre>
                  {refused && (
                    <p className={styles.reason} role="status">
                      Copy didn't work. Use “Read the message” to copy it by
                      hand.
                    </p>
                  )}
                </>
              ),
            },
            {
              id: "paste",
              state: "pending",
              title: arabic ? "ألصق الرسالة" : `Paste in ${tools[tool].name}`,
            },
            {
              id: "sign-in",
              state: "pending",
              title: arabic
                ? "سجّل الدخول ثم اضغط اتصال"
                : "Sign in, press Connect",
            },
          ]}
        />
      </Card>
    </main>
  );
}

const phoneViewport = {
  viewport: { value: "phone", isRotated: false },
} as const;

export const SentenceChoiceConnect: Story = {
  tags: ["rtl"],
  globals: { viewport: { value: "laptop" } },
  render: () => <ConnectTitle />,
};
export const SentenceChoiceConnectPhone: Story = {
  ...SentenceChoiceConnect,
  globals: phoneViewport,
  render: () => <ConnectTitle phone />,
};
export const SentenceChoiceConnectWide: Story = {
  ...SentenceChoiceConnect,
  globals: { viewport: { value: "desktop" } },
};
export const SentenceChoiceOpen: Story = {
  ...SentenceChoiceConnect,
  render: () => <ConnectTitle open />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const option = await within(canvasElement.ownerDocument.body).findByRole(
      "option",
      { selected: true },
    );
    const title = canvas.getByRole("heading", { level: 1, hidden: true });
    const triggers = within(title).getAllByRole("combobox", { hidden: true });

    await expect(getComputedStyle(option).letterSpacing).toBe("normal");
    for (const trigger of triggers) {
      await expect(getComputedStyle(trigger).letterSpacing).toBe(
        getComputedStyle(title).letterSpacing,
      );
    }
  },
};
export const SentenceChoiceOpenPhone: Story = {
  ...SentenceChoiceOpen,
  globals: phoneViewport,
  render: () => <ConnectTitle phone open />,
};
export const SentenceChoiceOneSpace: Story = {
  ...SentenceChoiceConnect,
  render: () => <ConnectTitle oneSpace />,
};
export const LongStepTitle: Story = {
  ...SentenceChoiceConnectPhone,
  render: () => <ConnectTitle phone long />,
};
export const Enlarged: Story = {
  ...SentenceChoiceConnectPhone,
  decorators: [
    (Story) => (
      <EnlargedText>
        <Story />
      </EnlargedText>
    ),
  ],
  render: () => <ConnectTitle phone long />,
};
export const Working: Story = {
  ...SentenceChoiceConnect,
  render: () => <ConnectTitle working />,
};
export const Refusal: Story = {
  ...SentenceChoiceConnect,
  render: () => <ConnectTitle refused />,
};
export const Arabic: Story = {
  ...SentenceChoiceConnectPhone,
  tags: ["!rtl"],
  globals: { ...phoneViewport, direction: "rtl" },
  render: () => <ConnectTitle phone arabic />,
};
