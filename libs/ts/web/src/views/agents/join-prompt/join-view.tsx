"use client";

import type { OverlayLifecycle } from "../../../shell/overlay-presence";
import { Button, type ButtonProps } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import {
  CopyButton,
  type CopyButtonState,
  type CopyButtonProps,
} from "@lorebay/ui/copy-button";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Input } from "@lorebay/ui/input";
import { SetupIllustration } from "@lorebay/ui/setup-picture";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Link } from "@lorebay/ui/link";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { Steps } from "@lorebay/ui/steps";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import {
  Check,
  Copy,
  ChevronRight,
  Link2,
  Plug,
  SquareTerminal,
} from "lucide-react";
import {
  useContext,
  useId,
  useRef,
  useState,
  type ReactNode,
  type Ref,
} from "react";
import { isReleased } from "../../../capabilities";
import { FrameWebBase } from "../../../shell/app-frame";
import { copyText } from "../../../shell/copy-text";
import {
  allowedRouteHref,
  externalWebHref,
  followRouteLink,
  routeIsVisible,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import { AgentPane } from "../my-agents/agent-pane";
import { ConnectSteps } from "./connect-steps";
import styles from "./join-view.module.css";

export type JoinTarget = { id: string; name: string; prompt: string };
type Tool = { id: string; label: string } & (
  | {
      kind: "chat";
      name: string;
      address: string;
      adminHref: string;
      skillHref?: string;
    }
  | { kind: "coding"; command?: string; steps?: string }
  | { kind: "other"; address?: string; skillHref?: string; steps?: string }
);
export type JoinTool = Tool;
export type ToolConnection =
  "ready" | "admin" | "waiting" | "expired" | "connected";

function connectedWords(label?: string): string {
  if (!label || label === "Other compatible tool") return "Connected";
  return `${label} is connected`;
}

function ConnectedLine({
  label,
  status = false,
}: {
  label?: string;
  status?: boolean;
}) {
  return (
    <p className={styles.connected} role={status ? "status" : undefined}>
      <Check size={18} aria-hidden="true" />
      {connectedWords(label)}
    </p>
  );
}

export interface JoinCardProps {
  targets: readonly JoinTarget[];
  target: JoinTarget;
  onTargetChange: (id: string) => void;
  onConnect: () => void;
  connectButton?: Ref<HTMLButtonElement>;
  namespace: string;
  connected: boolean;
  connectedTool?: string;
  offline: boolean;
  primary?: boolean;
  phone: boolean;
}

export interface JoinFlowProps extends JoinCardProps {
  view: "prompt" | "connect";
  released: ReadonlySet<string>;
  navigation?: RouteNavigation;
  tools: readonly Tool[];
  tool?: Tool;
  connection: ToolConnection;
  onToolChange: (id?: string) => void;
  onConnectStart: () => void;
  onAdmin: () => void;
  onCheck: () => void;
  onViewChange: (view: "prompt" | "connect") => void;
  server: string;
  ownServer?: boolean;
  onServerChange: (server: string) => void;
  onClose: () => void;
  lifecycle?: OverlayLifecycle;
}

function SpacePicker({
  target,
  targets,
  onTargetChange,
  phone,
}: JoinCardProps) {
  const label = useId();
  return (
    <div className={styles.field} data-phone={phone || undefined}>
      <span id={label}>Space</span>
      {targets.length > 1 ? (
        <Select
          value={target.id}
          onValueChange={(value) => {
            if (value != null) onTargetChange(value);
          }}
          presentation={phone ? "sheet" : "popover"}
        >
          <SelectTrigger className={styles.picker} aria-labelledby={label}>
            <SelectValue>{target.name}</SelectValue>
          </SelectTrigger>
          <SelectContent sheetTitle="Space">
            <SelectList>
              {targets.map(({ id, name }) => (
                <SelectItem key={id} value={id}>
                  {name}
                </SelectItem>
              ))}
            </SelectList>
          </SelectContent>
        </Select>
      ) : (
        <p>{target.name}</p>
      )}
    </div>
  );
}

function JoinPrompt({
  text,
  primary = false,
  phone,
  offline,
}: {
  text: string;
  primary?: boolean;
  phone: boolean;
  offline: boolean;
}) {
  const label = useId();
  const field = useRef<HTMLQuoteElement>(null);
  const [feedback, setFeedback] = useState<CopyButtonState>("idle");
  return (
    <div className={styles.promptStack}>
      <div className={styles.field}>
        <span id={label}>Prompt</span>
        <JoinPromptPreview previewRef={field} labelledBy={label}>
          {text}
        </JoinPromptPreview>
      </div>
      <CopyButton
        selectionRef={field}
        text={text}
        label="Copy a prompt for your agent"
        size={phone ? "touch" : "lg"}
        variant={primary ? "primary" : "secondary"}
        disabled={offline}
        onResult={setFeedback}
        announce={false}
      />
      <p className={styles.hint} role="status">
        {feedback === "failed"
          ? "Copy the selected prompt, then paste it into a new chat in your tool."
          : feedback === "copied"
            ? "Copied. Paste it into a new chat in your tool."
            : "Paste it into a new chat in your tool."}
      </p>
    </div>
  );
}

function JoinPromptPreview({
  previewRef,
  labelledBy,
  children,
  variant,
}: {
  previewRef: Ref<HTMLQuoteElement>;
  labelledBy?: string;
  children: ReactNode;
  variant?: "body";
}) {
  return (
    <blockquote
      aria-labelledby={labelledBy}
      className={styles.prompt}
      ref={previewRef}
      data-variant={variant}
      tabIndex={-1}
    >
      {children}
    </blockquote>
  );
}

function ConnectAnother({
  onClick,
  offline,
  phone,
  buttonRef,
}: {
  onClick: () => void;
  offline: boolean;
  phone: boolean;
  buttonRef?: Ref<HTMLButtonElement>;
}) {
  return (
    <Button
      className={styles.quiet}
      size={phone ? "touch" : "lg"}
      variant="ghost"
      disabled={offline}
      ref={buttonRef}
      onClick={onClick}
    >
      Connect another tool
      <ChevronRight
        className={styles.quietChevron}
        size={16}
        aria-hidden="true"
      />
    </Button>
  );
}

export function JoinCard(props: JoinCardProps) {
  const {
    target,
    connected,
    connectedTool,
    phone,
    offline,
    onConnect,
    primary,
    connectButton,
  } = props;
  const heading = useId();
  return (
    <Card
      render={<section />}
      className={styles.card}
      aria-labelledby={heading}
    >
      <h2 className={styles.heading} id={heading}>
        <Link2 size={18} aria-hidden="true" /> Join from chat
      </h2>
      <SpacePicker {...props} />
      <Steps
        className={styles.joinSteps}
        steps={[
          {
            id: "connect",
            state: connected ? "done" : "current",
            title: "Connect your tool",
            children: connected ? (
              <ConnectedLine label={connectedTool} />
            ) : (
              <Button
                size={phone ? "touch" : "lg"}
                variant={primary ? "primary" : "secondary"}
                disabled={offline}
                ref={connectButton}
                onClick={onConnect}
              >
                Connect a tool
              </Button>
            ),
          },
          {
            id: "join",
            state: connected ? "current" : "pending",
            title: "Paste the join prompt",
            children: connected ? (
              <>
                <JoinPrompt
                  key={target.prompt}
                  text={target.prompt}
                  phone={phone}
                  primary={primary}
                  offline={offline}
                />
                <ConnectAnother
                  onClick={onConnect}
                  phone={phone}
                  offline={offline}
                  buttonRef={connectButton}
                />
              </>
            ) : undefined,
          },
        ]}
      />
    </Card>
  );
}

export function AgentPromptCopy(
  props: Omit<Extract<CopyButtonProps, { iconOnly?: false }>, "onResult">,
) {
  const [failedText, setFailedText] = useState<string>();
  const [manualAttempt, setManualAttempt] = useState(0);
  return (
    <>
      <CopyButton
        {...props}
        failureAnnouncement={props.failureAnnouncement ?? ""}
        onResult={(result) => {
          if (result === "failed") setManualAttempt((attempt) => attempt + 1);
          setFailedText(result === "failed" ? props.text : undefined);
        }}
      />
      {failedText === props.text && (
        <ManualCopy
          key={manualAttempt}
          value={props.text}
          label="Text to copy by hand"
        />
      )}
    </>
  );
}

function ConnectionCopy({
  value,
  label,
  size,
  offline,
  onCopied,
  primary = true,
}: {
  value: string;
  label: string;
  size: ButtonProps["size"];
  offline: boolean;
  onCopied: () => void;
  primary?: boolean;
}) {
  const [state, setState] = useState<CopyButtonState>("idle");
  const [manualAttempt, setManualAttempt] = useState(0);
  const pending = useRef(false);
  const accepted = useRef(false);
  const [refusal, setRefusal] = useState(false);

  function accept() {
    if (accepted.current) return;
    accepted.current = true;
    setState("copied");
    void Promise.resolve()
      .then(onCopied)
      .catch(() => {
        setRefusal(true);
      });
  }

  async function copy() {
    if (pending.current || accepted.current) return;
    pending.current = true;
    try {
      await copyText(value);
    } catch {
      setManualAttempt((attempt) => attempt + 1);
      setState((current) => (current === "copied" ? current : "failed"));
      return;
    } finally {
      pending.current = false;
    }
    accept();
  }

  return (
    <>
      <Button
        size={size}
        variant={primary ? "primary" : "secondary"}
        leadingIcon={state === "copied" ? Check : Copy}
        disabled={offline || state === "copied"}
        onClick={() => void copy()}
      >
        {state === "copied"
          ? "Copied"
          : state === "failed"
            ? "Try again"
            : label}
      </Button>
      {state === "failed" && (
        <div
          className={styles.manual}
          onCopy={(event) => {
            if (
              event.currentTarget.ownerDocument.getSelection()?.toString() ===
              value
            )
              accept();
          }}
        >
          <ManualCopy
            key={manualAttempt}
            value={value}
            label="Text to copy by hand"
          />
          <Button size={size} variant="ghost" onClick={accept}>
            I copied it
          </Button>
        </div>
      )}
      <OutcomeLine
        outcome={
          refusal
            ? { kind: "refused", message: "Couldn’t save the connection step." }
            : undefined
        }
      />
    </>
  );
}

function ToolList({
  tools,
  tool,
  phone,
  offline,
  onToolChange,
  view,
}: JoinFlowProps) {
  const choice = (item: Tool) => (
    <Button
      key={item.id}
      size={phone ? "touch" : view === "connect" ? "md" : "lg"}
      className={styles.toolChoice}
      data-other={item.kind === "other" || undefined}
      aria-label={item.label}
      aria-pressed={tool?.id === item.id}
      disabled={offline}
      onClick={() => {
        onToolChange(item.id);
      }}
    >
      <span className={styles.toolIdentity}>
        {item.kind === "other" ? (
          <Plug size={24} aria-hidden="true" />
        ) : (
          <HarnessLogo
            harness={item.id}
            presentation="nested"
            variant="brand"
            size="header"
          />
        )}
        <span>{item.label}</span>
      </span>
    </Button>
  );
  const kinds = [
    { kind: "chat", label: "Chat app" },
    { kind: "coding", label: "Coding tool" },
    { kind: "other", label: "Other" },
  ] as const;
  return (
    <div className={styles.stack}>
      {kinds.map(({ kind, label }) => {
        const items = tools.filter((item) => item.kind === kind);
        return (
          items.length > 0 && (
            <section className={styles.stack} key={kind} aria-label={label}>
              <h3>{label}</h3>
              <div className={styles.toolOptions}>{items.map(choice)}</div>
            </section>
          )
        );
      })}
    </div>
  );
}

function JoinSkillLink({
  href,
  navigation,
  children,
}: {
  href: string;
  navigation: RouteNavigation;
  children: ReactNode;
}) {
  const base = useContext(FrameWebBase);
  const shared = allowedRouteHref(base, navigation, href);
  const destination = shared ?? externalWebHref(base, href);
  return (
    destination && (
      <Link
        href={destination}
        onClick={
          shared
            ? (event) => {
                followRouteLink(event, shared, navigation.onNavigate);
              }
            : undefined
        }
      >
        {children}
      </Link>
    )
  );
}

function JoinToolInstructions({
  tool,
  phone,
  offline,
  released,
  navigation,
  adminAddress,
  adminHref,
  connectView,
  onConnectStart,
  onAdmin,
  summary,
}: {
  tool: Tool;
  phone: boolean;
  offline: boolean;
  released: ReadonlySet<string>;
  navigation: RouteNavigation;
  adminAddress?: string;
  adminHref?: string;
  connectView: boolean;
  onConnectStart: () => void;
  onAdmin: () => void;
  summary?: boolean;
}) {
  const [adminOpen, setAdminOpen] = useState(false);
  const size = phone ? "touch" : "lg";
  const copyConnection = (value: string, label: string) => (
    <ConnectionCopy
      key={value}
      value={value}
      label={label}
      size={size}
      offline={offline}
      onCopied={onConnectStart}
      primary={!summary}
    />
  );
  if (tool.kind === "chat")
    return (
      <section className={styles.stack}>
        {summary ? (
          <p>
            Open Settings › Connectors › Add custom. Paste the name and address,
            choose Add, then Connect.
          </p>
        ) : (
          <div className={styles.steps}>
            {tool.id === "claude-app" ? (
              <>
                <SetupIllustration picture="connectors" />
                <SetupIllustration picture="add" />
              </>
            ) : (
              <>
                <div className={styles.picture}>
                  <span>1 · Open settings</span>
                  <p>Settings › Connectors › Add custom</p>
                </div>
                <div className={styles.picture}>
                  <span>2 · Add Lorebay</span>
                  <p>Paste the name and address. Choose Add, then Connect.</p>
                </div>
              </>
            )}
          </div>
        )}
        <div className={styles.copyField}>
          <span>{tool.name}</span>
          <AgentPromptCopy
            text={tool.name}
            label="Copy name"
            failedLabel="Try again"
            size={size}
            disabled={offline}
          />
        </div>
        <div className={styles.copyField}>
          <span>{tool.address}</span>
          {copyConnection(
            tool.address,
            summary ? "Copy connector address" : "Copy address",
          )}
        </div>
        {isReleased("admin_links", released) && (
          <Button
            size={size}
            variant="ghost"
            onClick={() => {
              setAdminOpen(!adminOpen);
            }}
            aria-expanded={adminOpen}
          >
            Can’t add connectors?
          </Button>
        )}
        {isReleased("admin_links", released) && adminOpen && (
          <>
            <p>
              Your workspace admin adds connectors in {tool.label}. Send them
              this link.
            </p>
            <ConnectionCopy
              key={adminAddress ?? tool.adminHref}
              value={adminAddress ?? tool.adminHref}
              label="Copy admin link"
              size={size}
              offline={offline}
              onCopied={onAdmin}
              primary={false}
            />
            {adminHref && (
              <Link
                href={adminHref}
                onClick={(event) => {
                  followRouteLink(event, adminHref, navigation.onNavigate);
                }}
              >
                Open the admin instructions
              </Link>
            )}
          </>
        )}
      </section>
    );
  if (tool.kind === "other")
    return (
      <section className={styles.stack}>
        {tool.address && (
          <>
            <p>
              Use this address in your tool’s settings. Sign-in opens in your
              browser.
            </p>
            <code className={styles.prompt}>{tool.address}</code>
            {copyConnection(tool.address, "Copy the address")}
          </>
        )}
        {tool.steps && (
          <ConnectSteps step={tool.steps} onCopy={onConnectStart} />
        )}
        {tool.skillHref && (
          <JoinSkillLink href={tool.skillHref} navigation={navigation}>
            Lorebay’s skill
          </JoinSkillLink>
        )}
      </section>
    );
  const instruction =
    "Paste this command into your terminal to install Lorebay’s plugin.";
  return (
    <section className={styles.stack}>
      {tool.steps && <ConnectSteps step={tool.steps} onCopy={onConnectStart} />}
      {tool.command && (
        <>
          {connectView ? (
            <>
              {tool.steps ? null : <p>{instruction}</p>}
              <div className={styles.command}>
                <code>{tool.command}</code>
                {copyConnection(
                  tool.command,
                  summary ? "Copy command" : "Copy the command",
                )}
              </div>
            </>
          ) : (
            <>
              <div className={styles.picture}>
                <SquareTerminal size={24} aria-hidden="true" />
                <p>{instruction}</p>
                <code>{tool.command}</code>
              </div>
              {copyConnection(
                tool.command,
                summary ? "Copy command" : "Copy the command",
              )}
            </>
          )}
        </>
      )}
      {(tool.command || tool.steps) && (
        <Disclosure>
          <DisclosureTrigger variant="line">Plugin commands</DisclosureTrigger>
          <DisclosurePanel>
            <ul>
              <li>Show the agent, space and organization for this folder.</li>
              <li>Change or clear the saved agent or space.</li>
              <li>Set or clear the server for this repository.</li>
              <li>Turn the stop reminder on or off.</li>
            </ul>
          </DisclosurePanel>
        </Disclosure>
      )}
    </section>
  );
}

function SkillStep({
  tool,
  phone,
  onDone,
  offline,
  navigation,
}: {
  tool: Extract<Tool, { kind: "chat" }> & { skillHref: string };
  offline: boolean;
  phone: boolean;
  onDone: () => void;
  navigation: RouteNavigation;
}) {
  const [open, setOpen] = useState(false);
  const size = phone ? "touch" : "lg";
  return (
    <>
      <Button
        className={styles.leftAction}
        size={size}
        variant="ghost"
        aria-expanded={open}
        onClick={() => {
          setOpen((current) => !current);
        }}
      >
        Last step: add Lorebay’s skill
      </Button>
      {open && (
        <div className={styles.picture}>
          {tool.id === "claude-app" ? (
            <div className={styles.illustration}>
              <SetupIllustration picture="skill" step={3} />
            </div>
          ) : (
            <p>Settings › Skills › Upload skill</p>
          )}
          <JoinSkillLink href={tool.skillHref} navigation={navigation}>
            Get Lorebay’s skill
          </JoinSkillLink>
          <Button size={size} disabled={offline} onClick={onDone}>
            Done
          </Button>
        </div>
      )}
    </>
  );
}

export function JoinToolConnection({
  tool,
  connection,
  phone,
  offline,
  released,
  navigation: navigationInput,
  server,
  ownServer = true,
  connectView = false,
  summary,
  onConnectStart,
  onAdmin,
  onCheck,
  onContinue,
}: {
  tool?: JoinTool;
  connection: ToolConnection;
  phone: boolean;
  offline: boolean;
  released: ReadonlySet<string>;
  navigation?: RouteNavigation;
  server?: string;
  ownServer?: boolean;
  connectView?: boolean;
  summary?: boolean;
  onConnectStart: () => void;
  onAdmin: () => void;
  onCheck: () => void;
  onContinue?: () => void;
}) {
  const base = useContext(FrameWebBase);
  const navigation = { ...navigationInput, released };
  let adminAddress: string | undefined;
  if (tool?.kind === "chat") {
    const options = {
      params: { tool: tool.id === "claude-app" ? "claude" : tool.id },
    };
    const scope = { namespace: navigation.namespace, released };
    adminAddress = allowedRouteHref(
      base,
      scope,
      tool.adminHref,
      "connector",
      options,
    );
    const input = server?.trim();
    if (!adminAddress && input) {
      const serverBase = /^https?:\/\//iu.test(input)
        ? input
        : `https://${input}`;
      adminAddress = allowedRouteHref(
        serverBase,
        scope,
        tool.adminHref,
        "connector",
        options,
      );
    }
  }
  const adminHref = routeIsVisible(navigation, "connector")
    ? adminAddress
    : undefined;
  const [completedSkills, setCompletedSkills] = useState(
    () => new Set<string>(),
  );
  const size = phone && !summary ? "touch" : "lg";
  return (
    <>
      {tool &&
        (connection === "ready" ||
          connection === "waiting" ||
          connection === "expired") && (
          <JoinToolInstructions
            key={tool.id}
            tool={tool}
            phone={phone}
            offline={offline}
            released={released}
            navigation={navigation}
            adminAddress={adminAddress}
            adminHref={adminHref}
            connectView={connectView}
            onConnectStart={onConnectStart}
            onAdmin={onAdmin}
            summary={summary}
          />
        )}
      {tool &&
        connection === "ready" &&
        (ownServer ? (
          <Button size={size} disabled={offline} onClick={onCheck}>
            Check connection
          </Button>
        ) : (
          <p className={styles.hint}>
            The connection is checked on that server.
          </p>
        ))}
      {isReleased("admin_links", released) &&
        tool?.kind === "chat" &&
        connection === "admin" && (
          <section className={styles.stack}>
            <p role="status">
              Waiting for your admin · when it’s added, choose Connect in{" "}
              {tool.label}.
            </p>
            {tool.id === "claude-app" ? (
              <div className={styles.illustration}>
                <SetupIllustration picture="admin" />
              </div>
            ) : (
              <div className={styles.picture}>
                <p>Settings › Connectors › Lorebay › Connect</p>
              </div>
            )}
            <AgentPromptCopy
              text={adminAddress ?? tool.adminHref}
              label="Copy link again"
              failedLabel="Try again"
              size={size}
              disabled={offline}
            />
          </section>
        )}
      {tool && (connection === "waiting" || connection === "expired") && (
        <section className={styles.stack}>
          <p role="status">
            {connection === "waiting"
              ? `Waiting for ${tool.label}…`
              : `Connection expired for ${tool.label}.`}
          </p>
          {ownServer ? (
            <Button size={size} disabled={offline} onClick={onCheck}>
              {connection === "waiting" ? "Check connection" : "Try again"}
            </Button>
          ) : (
            <p className={styles.hint}>
              The connection is checked on that server.
            </p>
          )}
        </section>
      )}
      {tool && connection === "connected" && (
        <section className={styles.stack}>
          <ConnectedLine
            status
            label={tool.kind === "other" ? undefined : tool.label}
          />
          {tool.kind === "chat" &&
            tool.skillHref &&
            !completedSkills.has(tool.id) && (
              <SkillStep
                key={tool.id}
                tool={{ ...tool, skillHref: tool.skillHref }}
                phone={phone}
                offline={offline}
                navigation={navigation}
                onDone={() => {
                  setCompletedSkills((current) =>
                    new Set(current).add(tool.id),
                  );
                }}
              />
            )}
          {onContinue && (
            <Button
              size={size}
              variant="primary"
              disabled={offline}
              onClick={onContinue}
            >
              Continue to the join prompt
            </Button>
          )}
        </section>
      )}
    </>
  );
}

export function JoinFlow(props: JoinFlowProps) {
  const {
    view,
    target,
    namespace,
    released,
    phone,
    offline,
    tool,
    connection,
    onConnectStart,
    onViewChange,
    onToolChange,
    onClose,
    lifecycle,
  } = props;
  const connectView = view === "connect";
  const connectedPrompt =
    !connectView && (props.connected || connection === "connected");
  const connectedDone = connectedPrompt || connection === "connected";
  return (
    <AgentPane
      title={
        connectView ? `Connect a tool to ${namespace}` : "Copy the join prompt"
      }
      variant={connectView ? "connect" : "join"}
      phone={phone}
      onClose={onClose}
      {...lifecycle}
    >
      <div className={styles.stack} data-phone={phone || undefined}>
        <Steps
          className={styles.joinSteps}
          steps={[
            {
              id: "connect",
              state: connectedDone ? "done" : "current",
              title: "Connect your tool",
              children: (
                <div className={styles.stack}>
                  {(connectView || !connectedPrompt) && <ToolList {...props} />}
                  {connectedPrompt && !(tool && connection === "connected") ? (
                    <ConnectedLine
                      status
                      label={tool?.label ?? props.connectedTool}
                    />
                  ) : (
                    <JoinToolConnection
                      tool={tool}
                      connection={connection}
                      phone={phone}
                      offline={offline}
                      released={released}
                      navigation={props.navigation}
                      server={props.server}
                      ownServer={props.ownServer ?? true}
                      connectView={connectView}
                      onConnectStart={onConnectStart}
                      onAdmin={props.onAdmin}
                      onCheck={props.onCheck}
                      onContinue={
                        connectView
                          ? () => {
                              onViewChange("prompt");
                            }
                          : undefined
                      }
                    />
                  )}
                </div>
              ),
            },
            {
              id: "join",
              state: connectedDone ? "current" : "pending",
              title: "Paste the join prompt",
              children: !connectView && (
                <div className={styles.stack}>
                  <SpacePicker {...props} />
                  <JoinPrompt
                    key={target.prompt}
                    text={target.prompt}
                    phone={phone}
                    primary={connectedPrompt && connection !== "ready"}
                    offline={offline}
                  />
                  {connectedPrompt && (
                    <ConnectAnother
                      phone={phone}
                      offline={offline}
                      onClick={() => {
                        onToolChange();
                        onViewChange("connect");
                      }}
                    />
                  )}
                </div>
              ),
            },
          ]}
        />
        {connectView && (
          <details className={styles.advanced}>
            <summary>Advanced · Use another server</summary>
            <label className={styles.field}>
              Server address
              <Input
                value={props.server}
                onChange={(event) => {
                  props.onServerChange(event.currentTarget.value);
                }}
                disabled={offline}
              />
            </label>
          </details>
        )}
      </div>
    </AgentPane>
  );
}
