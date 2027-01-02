"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import type { OverlayLifecycle } from "../../../shell/overlay-presence";
import { SheetDetails } from "../../../shell/sheet-details";
import { AgentMark, type AgentMarkProps } from "@lorebay/ui/agent-mark";
import { Button, type ButtonProps } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import {
  CopyButton,
  type CopyButtonState,
  type CopyButtonProps,
} from "@lorebay/ui/copy-button";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Input } from "@lorebay/ui/input";
import { Spinner } from "@lorebay/ui/spinner";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { DialogTitle } from "@lorebay/ui/dialog";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { FactList } from "@lorebay/ui/fact-list";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverTrigger,
} from "@lorebay/ui/popover";
import { Steps } from "@lorebay/ui/steps";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Check, ChevronRight, Copy, Link2, Plug, X } from "lucide-react";
import {
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type Ref,
  type RefObject,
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
import {
  ConnectMessage,
  messageSteps,
  showMessageLabel,
  type MessageToolId,
} from "./connect-message";
import { ConnectSteps } from "./connect-steps";
import { CopyValue } from "./copy-value";
import styles from "./join-view.module.css";

export type JoinTarget = { id: string; name: string; prompt?: string };
/** Which tool Lorebay suggests its plugin for. */
export type PluginTool = "claude-code" | "codex";
/** The request a person pastes into Claude Code or Codex, offered until Lorebay hears from the plugin. */
export type PluginOffer = {
  request: string;
  tool?: PluginTool;
  onDismiss: () => void;
};
type ChatTool = {
  id: string;
  label: string;
  kind: "chat";
  name: string;
  address: string;
  adminHref: string;
  /** A server's own line under the app's steps. */
  note?: string;
};
type Tool =
  | ChatTool
  | {
      id: MessageToolId;
      label: string;
      kind: "message";
      message?: string;
      byHand?: string;
    }
  | {
      id: string;
      label: string;
      kind: "other";
      address: string;
      skillHref?: string;
    };
export type JoinTool = Tool;
/** `linked` was connected before the panel opened; `shown` then asked for the message. */
export type ToolConnection =
  "ready" | "admin" | "waiting" | "expired" | "connected" | "linked" | "shown";

function ConnectedLine({
  label,
  code,
  justConnected = false,
  status = false,
  ref,
}: {
  label?: string;
  code?: string;
  justConnected?: boolean;
  status?: boolean;
  ref?: Ref<HTMLParagraphElement>;
}) {
  const t = useTranslations();
  const text =
    justConnected && code === "claude-code"
      ? t("web.connectAi.control.connectedClaudeCode")
      : justConnected && code === "codex"
        ? t("web.connectAi.control.connectedCodex")
        : justConnected && code === "antigravity"
          ? t("web.connectAi.control.connectedAntigravity")
          : code === "other" || !code || !label
            ? t("web.connectAi.control.connected")
            : t("web.connectAi.control.connectedTool", { tool: label });
  return (
    <p
      className={styles.connected}
      role={status ? "status" : undefined}
      ref={ref}
      tabIndex={ref ? -1 : undefined}
    >
      <Check size={18} aria-hidden="true" />
      {text}
    </p>
  );
}

export interface JoinCardProps {
  targets: readonly JoinTarget[];
  target: JoinTarget;
  /** False when the prompt joins the organization before any space exists. */
  inSpace?: boolean;
  onTargetChange: (id: string) => void;
  onConnect: () => void;
  connectButton?: Ref<HTMLButtonElement>;
  namespace: string;
  connected: boolean;
  connectedTool?: string;
  connectedToolCode?: string;
  offline: boolean;
  primary?: boolean;
  phone: boolean;
  plugin?: PluginOffer;
  loading?: boolean;
  loadingLabel?: string;
  error?: string;
  retryLabel?: string;
  onRetry?: () => void;
}

export type JoinedAgent = {
  agentId?: string;
  agentName: string;
  spaceId?: string;
  spaceName: string;
  harness?: AgentMarkProps["harness"];
  tone?: AgentMarkProps["tone"];
  plugin?: PluginOffer;
};

export interface JoinFlowProps extends JoinCardProps {
  title?: string;
  /** False when the prompt joins the organization before any space exists. */
  inSpace?: boolean;
  /** Confirmed roster membership for the selected space (never set from sign-in alone). */
  joined?: JoinedAgent;
  view: "prompt" | "connect";
  released: ReadonlySet<string>;
  navigation?: RouteNavigation;
  tools: readonly Tool[];
  tool?: Tool;
  connection: ToolConnection;
  onToolChange: (id?: string) => void;
  onShowMessage: (id: string) => void;
  onConnectStart: () => void;
  onAdmin: () => void;
  onCheck: () => void;
  onViewChange: (view: "prompt" | "connect") => void;
  server: string;
  ownServer?: boolean;
  error?: string;
  onRetry?: () => void;
  onServerChange: (server: string) => void;
  onClose: () => void;
  lifecycle?: OverlayLifecycle;
  /** Draws the steps over the page on a computer too. */
  overlay?: boolean;
  focusReturn?: () => HTMLElement | null;
}

function SpacePicker({
  target,
  targets,
  onTargetChange,
  phone,
  row = false,
}: JoinCardProps & { row?: boolean }) {
  const t = useTranslations();
  const label = useId();
  return (
    <div
      className={row ? styles.rowField : styles.field}
      data-phone={phone || undefined}
    >
      <span id={label} className={row ? styles.rowLabel : undefined}>
        {t("web.connectAi.join.space")}
      </span>
      {targets.length > 1 ? (
        <Select
          value={target.id}
          onValueChange={(value) => {
            if (value != null) onTargetChange(value);
          }}
          presentation={phone ? "sheet" : "popover"}
        >
          <SelectTrigger
            variant={row ? "row" : "field"}
            className={row ? styles.rowPicker : styles.picker}
            aria-labelledby={label}
          >
            <SelectValue>{target.name}</SelectValue>
          </SelectTrigger>
          <SelectContent align="end" sheetTitle={t("web.connectAi.join.space")}>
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
        <p className={row ? styles.rowValue : undefined}>{target.name}</p>
      )}
    </div>
  );
}

function toolDetail(t: Translate, id: string) {
  switch (id) {
    case "claude-app":
      return t("web.connectAi.join.toolDetailClaude");
    case "antigravity":
      return t("web.connectAi.join.toolDetailAntigravity");
    case "other":
      return t("web.connectAi.join.toolDetailOther");
    default:
      return undefined;
  }
}

function ToolRowIdentity({
  id,
  label,
  detail,
  detailId,
}: {
  id: string;
  label: string;
  detail?: string;
  detailId?: string;
}) {
  return (
    <span
      className={styles.toolIdentity}
      data-described={Boolean(detail) || undefined}
    >
      {id === "other" ? (
        <Plug size={18} aria-hidden="true" />
      ) : (
        <HarnessLogo
          harness={id}
          namedBy={label}
          presentation="nested"
          variant="brand"
          size="header"
        />
      )}
      {detail ? (
        <span className={styles.toolItemText}>
          <span className={styles.toolLabelText}>{label}</span>
          <span className={styles.toolItemDetail} id={detailId}>
            {detail}
          </span>
        </span>
      ) : (
        <span className={styles.toolLabelText}>{label}</span>
      )}
    </span>
  );
}

function ToolSelectItem({ item }: { item: Pick<Tool, "id" | "label"> }) {
  const t = useTranslations();
  const detail = toolDetail(t, item.id);
  const detailId = useId();
  return (
    <SelectItem
      value={item.id}
      label={item.label}
      aria-describedby={detail ? detailId : undefined}
    >
      <ToolRowIdentity
        id={item.id}
        label={item.label}
        detail={detail}
        detailId={detailId}
      />
    </SelectItem>
  );
}

function ToolSelect({
  tools,
  tool,
  phone,
  offline,
  onToolChange,
}: {
  tools: readonly Pick<Tool, "id" | "label">[];
  tool?: Pick<Tool, "id" | "label">;
  phone: boolean;
  offline: boolean;
  onToolChange: (id: string) => void;
}) {
  const t = useTranslations();
  const label = useId();
  return (
    <div className={styles.rowField} data-phone={phone || undefined}>
      <span id={label} className={styles.rowLabel}>
        {t("web.connectAi.join.tool")}
      </span>
      <Select
        value={tool?.id ?? null}
        disabled={offline}
        onValueChange={(value) => {
          if (value != null) onToolChange(value);
        }}
        presentation={phone ? "sheet" : "popover"}
      >
        <SelectTrigger
          variant="row"
          className={styles.rowPicker}
          aria-labelledby={label}
        >
          <SelectValue>
            {tool ? (
              <ToolRowIdentity id={tool.id} label={tool.label} />
            ) : (
              t("web.connectAi.join.chooseTool")
            )}
          </SelectValue>
        </SelectTrigger>
        <SelectContent align="end" sheetTitle={t("web.connectAi.join.tool")}>
          <SelectList>
            {tools.map((item) => (
              <ToolSelectItem key={item.id} item={item} />
            ))}
          </SelectList>
        </SelectContent>
      </Select>
    </div>
  );
}

export function PluginSuggestion({
  request,
  tool = "claude-code",
  phone,
  offline,
  notNow,
  children,
}: {
  request: string;
  tool?: PluginTool;
  phone: boolean;
  offline: boolean;
  notNow?: ReactNode;
  children?: ReactNode;
}) {
  const t = useTranslations();
  const brand = t("brand");
  const codex = tool === "codex";
  const facts = [
    {
      id: "runs",
      label: t("web.connectAi.join.pluginFactRuns"),
      value: t("web.connectAi.join.pluginValueRuns"),
    },
    {
      id: "uses",
      label: t("web.connectAi.join.pluginFactUses"),
      value: t("web.connectAi.join.pluginValueUses", { brand }),
    },
    {
      id: "saves",
      label: t("web.connectAi.join.pluginFactSaves"),
      value: t("web.connectAi.join.pluginValueSaves"),
    },
    {
      id: "neverSends",
      label: t("web.connectAi.join.pluginFactNeverSends"),
      value: t("web.connectAi.join.pluginValueNeverSends"),
    },
    ...(codex
      ? [
          {
            id: "starts",
            label: t("web.connectAi.join.pluginFactStarts"),
            value: t("web.connectAi.join.pluginValueStarts"),
          },
          {
            id: "linux",
            label: t("web.connectAi.join.pluginFactLinux"),
            value: t("web.connectAi.join.pluginValueLinux"),
          },
        ]
      : []),
    {
      id: "remove",
      label: t("web.connectAi.join.pluginFactRemove"),
      value: t(
        codex
          ? "web.connectAi.join.pluginValueRemoveCodex"
          : "web.connectAi.join.pluginValueRemoveClaudeCode",
      ),
    },
  ];
  return (
    <div className={styles.plugin}>
      <div className={styles.pluginRow} data-phone={phone || undefined}>
        <div className={styles.pluginMeta}>
          <strong>
            {t("web.connectAi.join.pluginName", {
              tool: codex ? "codex" : "claudeCode",
            })}
          </strong>
          <span className={styles.hint}>
            {t("web.connectAi.join.pluginSummary", {
              tool: codex ? "codex" : "claudeCode",
            })}
          </span>
        </div>
        <div className={styles.pluginRowActions}>
          <AgentPromptCopy
            text={request}
            label={t("web.connectAi.join.copyRequest")}
            variant="secondary"
            size={phone ? "touch" : "md"}
            hideIcon={!phone}
            disabled={offline}
          />
          {notNow}
        </div>
      </div>
      <SheetDetails
        phone={phone}
        label={t("web.connectAi.join.pluginWhatItDoes")}
        phoneLabel={t("web.connectAi.join.pluginWhatItDoes")}
        backLabel={t("web.connectAi.join.back")}
      >
        <div className={styles.pluginDetails}>
          <FactList variant="sheet" facts={facts} />
          <p className={styles.hint}>
            {codex
              ? t("web.connectAi.join.pluginAlreadyAddedCodex", { brand })
              : t("web.connectAi.join.pluginAlreadyAddedClaudeCode")}
          </p>
          {children}
        </div>
      </SheetDetails>
    </div>
  );
}

/** The suggestion with its close button, which hides it until the page loads again. */
export function OfferedPlugin({
  plugin,
  phone,
  offline,
  showClose = true,
  returnFocus,
}: {
  plugin: PluginOffer;
  phone: boolean;
  offline: boolean;
  showClose?: boolean;
  returnFocus: RefObject<HTMLElement | null>;
}) {
  const t = useTranslations();
  return (
    <PluginSuggestion
      request={plugin.request}
      tool={plugin.tool}
      phone={phone}
      offline={offline}
      notNow={
        showClose ? (
          <IconButton
            size="sm"
            icon={X}
            label={t("web.connectAi.join.notNow")}
            onClick={() => {
              returnFocus.current?.focus();
              plugin.onDismiss();
            }}
          />
        ) : undefined
      }
    />
  );
}

/** The same suggestion behind the tool that hasn’t run the plugin yet. */
export function PluginHint({
  request,
  tool = "claude-code",
  phone,
  offline = false,
}: {
  request: string;
  tool?: PluginTool;
  phone: boolean;
  offline?: boolean;
}) {
  const t = useTranslations();
  const size = phone ? "touch" : "sm";
  const suggested = t("web.connectAi.join.pluginSuggested");
  return (
    <Popover presentation={phone ? "sheet" : "popover"}>
      <PopoverTrigger
        render={<Button variant="ghost" size={size} />}
        className={styles.pluginTrigger}
      >
        {suggested}
      </PopoverTrigger>
      <PopoverContent aria-label={suggested}>
        <PluginSuggestion
          request={request}
          tool={tool}
          phone={phone}
          offline={offline}
          notNow={
            <PopoverClose
              render={
                <IconButton
                  size="sm"
                  icon={X}
                  label={t("web.connectAi.join.notNow")}
                />
              }
            />
          }
        />
      </PopoverContent>
    </Popover>
  );
}

function JoinPrompt({
  text,
  toolLabel,
  primary = false,
  phone,
  offline,
  plugin,
  sheet = false,
}: {
  text?: string;
  toolLabel?: string;
  primary?: boolean;
  phone: boolean;
  offline: boolean;
  plugin?: PluginOffer;
  sheet?: boolean;
}) {
  const t = useTranslations();
  const label = useId();
  const field = useRef<HTMLQuoteElement>(null);
  const copyTrigger = useRef<HTMLButtonElement>(null);
  const [feedback, setFeedback] = useState<CopyButtonState>("idle");
  const [opened, setOpened] = useState(false);
  // Select the prompt after a collapsed phone disclosure expands.
  useLayoutEffect(() => {
    if (
      feedback === "failed" &&
      (!sheet || !phone || opened) &&
      field.current
    ) {
      field.current.ownerDocument
        .getSelection()
        ?.selectAllChildren(field.current);
    }
  }, [feedback, sheet, phone, opened]);
  if (!text) return null;
  const isMac =
    typeof navigator !== "undefined" &&
    /mac/iu.test(navigator.platform || navigator.userAgent);
  const preview = (
    <JoinPromptPreview previewRef={field} labelledBy={label}>
      {text}
    </JoinPromptPreview>
  );
  const hint =
    feedback === "failed"
      ? t(
          isMac
            ? "web.connectAi.join.promptCopyFailedMac"
            : "web.connectAi.join.promptCopyFailed",
        )
      : toolLabel
        ? t(
            phone
              ? "web.connectAi.join.pasteIntoToolChatPhone"
              : "web.connectAi.join.pasteIntoToolChat",
            { tool: toolLabel },
          )
        : t(
            feedback === "copied"
              ? "web.connectAi.join.promptCopied"
              : "web.connectAi.join.promptPasteHint",
          );
  return (
    <div className={styles.promptStack}>
      {!sheet && (
        <div className={styles.field}>
          <span id={label}>{t("web.connectAi.join.prompt")}</span>
          {preview}
        </div>
      )}
      {sheet && !phone && (
        <div className={styles.field}>
          <span id={label} className={styles.srOnly}>
            {t("web.connectAi.join.prompt")}
          </span>
          {preview}
        </div>
      )}
      {sheet && phone && (
        <span id={label} className={styles.srOnly}>
          {t("web.connectAi.join.prompt")}
        </span>
      )}
      {!sheet && (
        <p className={styles.hint} role="status">
          {hint}
        </p>
      )}
      {sheet && (
        <p className={styles.lead} role="status">
          {hint}
        </p>
      )}
      <CopyButton
        ref={copyTrigger}
        className={sheet ? styles.wide : undefined}
        selectionRef={field}
        text={text}
        label={t("web.connectAi.join.copyPromptForAgent")}
        copiedLabel={t("web.connectAi.join.copied")}
        size={phone ? "touch" : "lg"}
        variant={primary ? "primary" : "secondary"}
        disabled={offline || !text}
        onResult={(result) => {
          setFeedback(result);
          if (result === "failed" && sheet && phone) setOpened(true);
        }}
        announce={false}
      />
      {sheet && phone && (
        <Disclosure open={opened} onOpenChange={setOpened}>
          <DisclosureTrigger variant="line">
            {t("web.connectAi.join.readThePrompt")}
          </DisclosureTrigger>
          <DisclosurePanel>{preview}</DisclosurePanel>
        </Disclosure>
      )}
      {plugin && (
        <OfferedPlugin
          plugin={plugin}
          phone={phone}
          offline={offline}
          returnFocus={sheet && phone ? copyTrigger : field}
        />
      )}
    </div>
  );
}

export function JoinPromptPreview({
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
  const t = useTranslations();
  return (
    <Button
      className={styles.quiet}
      size={phone ? "touch" : "lg"}
      variant="ghost"
      disabled={offline}
      ref={buttonRef}
      onClick={onClick}
    >
      {t("web.connectAi.join.connectAnotherTool")}
    </Button>
  );
}

export function JoinCard(props: JoinCardProps) {
  const t = useTranslations();
  const {
    target,
    inSpace = true,
    connected,
    connectedTool,
    connectedToolCode,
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
        <Link2 size={18} aria-hidden="true" />{" "}
        {t("web.connectAi.join.joinFromChat")}
      </h2>
      {inSpace && <SpacePicker {...props} />}
      <Steps
        className={styles.joinSteps}
        steps={[
          {
            id: "connect",
            state: connected ? "done" : "current",
            title: t("web.connectAi.join.connectYourTool"),
            children: connected ? (
              <ConnectedLine label={connectedTool} code={connectedToolCode} />
            ) : (
              <div className={styles.stack}>
                {props.error ? (
                  <JoinReadError
                    error={props.error}
                    phone={phone}
                    offline={offline}
                    onRetry={props.onRetry}
                  />
                ) : (
                  props.loading && <GettingMessage />
                )}
                <Button
                  size={phone ? "touch" : "lg"}
                  variant={primary ? "primary" : "secondary"}
                  disabled={offline}
                  ref={connectButton}
                  onClick={onConnect}
                >
                  {t("web.connectAi.join.connectTool")}
                </Button>
              </div>
            ),
          },
          {
            id: "join",
            state: connected ? "current" : "pending",
            title: t("web.connectAi.join.pasteJoinPrompt"),
            children: connected ? (
              <>
                {props.error ? (
                  <JoinReadError
                    error={props.error}
                    phone={phone}
                    offline={offline}
                    onRetry={props.onRetry}
                  />
                ) : props.loading || !target.prompt ? (
                  <GettingMessage />
                ) : (
                  <JoinPrompt
                    key={target.prompt}
                    text={target.prompt}
                    phone={phone}
                    primary={primary}
                    offline={offline}
                  />
                )}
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
  const t = useTranslations();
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
          label={t("web.connectAi.join.textToCopyByHand")}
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
}: {
  value: string;
  label: string;
  size: ButtonProps["size"];
  offline: boolean;
  onCopied: () => void;
}) {
  const t = useTranslations();
  const [state, setState] = useState<CopyButtonState>("idle");
  const [manualAttempt, setManualAttempt] = useState(0);
  const pending = useRef(false);
  const accepted = useRef(false);
  const [refusal, setRefusal] = useState(false);

  useEffect(() => {
    if (state !== "copied") return;
    const timer = setTimeout(() => {
      accepted.current = false;
      setState("idle");
    }, 2000);
    return () => {
      clearTimeout(timer);
    };
  }, [state]);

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
        leadingIcon={state === "copied" ? Check : Copy}
        disabled={offline || state === "copied"}
        onClick={() => void copy()}
      >
        {state === "copied"
          ? t("web.connectAi.join.copied")
          : state === "failed"
            ? t("web.connectAi.status.tryAgain")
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
            label={t("web.connectAi.join.textToCopyByHand")}
          />
          <Button size={size} variant="ghost" onClick={accept}>
            {t("web.connectAi.join.iCopiedIt")}
          </Button>
        </div>
      )}
      <OutcomeLine
        outcome={
          refusal
            ? {
                kind: "refused",
                message: t("web.connectAi.join.saveConnectionStepFailed"),
              }
            : undefined
        }
      />
    </>
  );
}

const primaryTools = new Set(["claude-app", "claude-code", "codex"]);

export function ToolList({
  tools,
  tool,
  phone,
  offline,
  rows = false,
  onToolChange,
}: {
  /** One full-width row per tool. */
  rows?: boolean;
  tools: readonly Pick<Tool, "id" | "label">[];
  tool?: Pick<Tool, "id">;
  phone: boolean;
  offline: boolean;
  onToolChange: (id: string) => void;
}) {
  const t = useTranslations();
  const choice = (item: Pick<Tool, "id" | "label">) => {
    const label = item.label;
    return (
      <Button
        key={item.id}
        size={phone ? "touch" : "lg"}
        className={styles.toolChoice}
        aria-label={label}
        aria-pressed={tool?.id === item.id}
        disabled={offline}
        onClick={() => {
          onToolChange(item.id);
        }}
      >
        <span className={styles.toolIdentity}>
          {item.id === "other" ? (
            <Plug size={24} aria-hidden="true" />
          ) : (
            <HarnessLogo
              harness={item.id}
              namedBy={label}
              presentation="nested"
              variant="brand"
              size="header"
            />
          )}
          <span>{label}</span>
        </span>
      </Button>
    );
  };
  const more = tools.filter((item) => !primaryTools.has(item.id));
  const isSecondary = tool !== undefined && !primaryTools.has(tool.id);
  const [moreOpen, setMoreOpen] = useState(isSecondary);
  const [openedForTool, setOpenedForTool] = useState<string | undefined>(
    isSecondary ? tool.id : undefined,
  );
  if (isSecondary && tool.id !== openedForTool) {
    setOpenedForTool(tool.id);
    setMoreOpen(true);
  } else if (!isSecondary && openedForTool !== undefined) {
    setOpenedForTool(undefined);
  }
  return (
    <div className={styles.stack} data-phone={rows || undefined}>
      <div className={styles.toolOptions}>
        {tools.filter((item) => primaryTools.has(item.id)).map(choice)}
      </div>
      {more.length > 0 && (
        <Disclosure open={moreOpen} onOpenChange={setMoreOpen}>
          <DisclosureTrigger variant="inline">
            {t("web.connectAi.join.more")}
          </DisclosureTrigger>
          <DisclosurePanel>
            <div className={styles.toolOptions}>{more.map(choice)}</div>
          </DisclosurePanel>
        </Disclosure>
      )}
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
  const destination =
    shared ??
    (href === URL.parse("/v1/skill", base)?.href
      ? href
      : externalWebHref(base, href));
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

function ClaudeSteps({
  tool,
  prompt,
  phone,
  offline,
  released,
  navigation,
  adminAddress,
  adminHref,
  onConnectStart,
  onAdmin,
}: {
  tool: ChatTool;
  prompt: string;
  phone: boolean;
  offline: boolean;
  released: ReadonlySet<string>;
  navigation: RouteNavigation;
  adminAddress?: string;
  adminHref?: string;
  onConnectStart: () => void;
  onAdmin: () => void;
}) {
  const t = useTranslations();
  const brand = t("brand");
  const [managed, setManaged] = useState(false);
  const [copyFailed, setCopyFailed] = useState(false);
  const [manualAttempt, setManualAttempt] = useState(0);
  const size = phone ? "touch" : "lg";
  const promptLabel = useId();
  const box = (boxLabel: string, value: string, label: string) => (
    <CopyValue
      boxLabel={boxLabel}
      value={value}
      label={label}
      phone={phone}
      offline={offline}
      onCopied={onConnectStart}
    />
  );
  return (
    <section className={styles.stack}>
      {phone && <p>{t("web.connectAi.join.claudePhoneHint")}</p>}
      <ol className={styles.instructions}>
        {managed ? (
          <>
            <li>
              <p>{t("web.connectAi.join.claudeManagedStep1")}</p>
              {box(
                t("web.connectAi.join.address"),
                tool.address,
                t("web.connectAi.join.copyAddress"),
              )}
            </li>
            <li>
              <p>
                {t.rich("web.connectAi.join.claudeManagedStep2", {
                  brand,
                  link: (chunks) => (
                    <VendorLink href="https://claude.ai/customize/connectors/yours">
                      {chunks}
                    </VendorLink>
                  ),
                })}
              </p>
            </li>
          </>
        ) : (
          <>
            <li>
              <p>
                {t.rich("web.connectAi.join.claudeSelfStep1", {
                  phone: phone ? "yes" : "no",
                  link: (chunks) => (
                    <VendorLink href="https://claude.ai/customize/connectors">
                      {chunks}
                    </VendorLink>
                  ),
                })}
              </p>
              {box(
                t("web.connectAi.join.name"),
                tool.name,
                t("web.connectAi.join.copyName"),
              )}
              {box(
                t("web.connectAi.join.address"),
                tool.address,
                t("web.connectAi.join.copyAddress"),
              )}
            </li>
            <li>
              <p>{t("web.connectAi.join.claudeSelfStep2")}</p>
            </li>
          </>
        )}
        <li>
          <p id={promptLabel}>
            {t("web.connectAi.join.claudeStep3", { brand })}
          </p>
        </li>
      </ol>
      <CopyButton
        className={styles.wide}
        text={prompt}
        persistFailure
        label={t("web.connectAi.join.copyPrompt")}
        variant="primary"
        size={size}
        disabled={offline || !prompt}
        onResult={(result) => {
          setCopyFailed(result === "failed");
          if (result === "failed") setManualAttempt((attempt) => attempt + 1);
          if (result === "copied") onConnectStart();
        }}
      />
      {copyFailed && (
        <ManualCopy
          key={manualAttempt}
          value={prompt}
          label={t("web.connectAi.join.textToCopyByHand")}
        />
      )}
      <Button
        className={styles.quiet}
        size={size}
        variant="ghost"
        trailingIcon={ChevronRight}
        onClick={() => {
          setManaged(!managed);
        }}
      >
        {managed
          ? t("web.connectAi.join.manageSelf")
          : t("web.connectAi.join.manageCompany")}
      </Button>
      {managed && isReleased("admin_links", released) && (
        <>
          <ConnectionCopy
            key={adminAddress ?? tool.adminHref}
            value={adminAddress ?? tool.adminHref}
            label={t("web.connectAi.join.copyAdminLink")}
            size={size}
            offline={offline}
            onCopied={onAdmin}
          />
          {adminHref && (
            <Link
              href={adminHref}
              onClick={(event) => {
                followRouteLink(event, adminHref, navigation.onNavigate);
              }}
            >
              {t("web.connectAi.join.openAdminInstructions")}
            </Link>
          )}
        </>
      )}
      {tool.note && <p className={styles.hint}>{tool.note}</p>}
    </section>
  );
}

function VendorLink({
  href,
  children,
}: {
  href: string;
  children?: ReactNode;
}) {
  return (
    <Link href={href} target="_blank" rel="noreferrer">
      {children ?? href.replace("https://", "")}
    </Link>
  );
}

export function AddressStep({
  tool,
  phone,
  offline,
  navigation,
  onConnectStart,
}: {
  tool: Extract<Tool, { kind: "other" }>;
  phone: boolean;
  offline: boolean;
  navigation: RouteNavigation;
  onConnectStart: () => void;
}) {
  const t = useTranslations();
  const { skillHref } = tool;
  return (
    <section className={styles.stack}>
      <p>{t("web.connectAi.join.addressStepHint")}</p>
      <CopyValue
        value={tool.address}
        label={t("web.connectAi.join.copyAddress")}
        phone={phone}
        offline={offline}
        onCopied={onConnectStart}
      />
      <p>{t("web.connectAi.join.addressStepBrowser")}</p>
      {skillHref && isReleased("web", navigation.released) && (
        <p>
          {t.rich("web.connectAi.join.addressStepSkill", {
            brand: t("brand"),
            link: (chunks) => (
              <JoinSkillLink href={skillHref} navigation={navigation}>
                {chunks}
              </JoinSkillLink>
            ),
          })}
        </p>
      )}
    </section>
  );
}

export function WaitingStatus({
  label,
  connection,
  phone,
  offline,
  showWhenReady = true,
  onCheck,
}: {
  label: string;
  connection: ToolConnection;
  phone: boolean;
  offline: boolean;
  showWhenReady?: boolean;
  onCheck: () => void;
}) {
  const t = useTranslations();
  if ((showWhenReady && connection === "ready") || connection === "waiting")
    return (
      <p className={styles.waiting} role="status">
        <span className={styles.waitDot} aria-hidden="true" />
        {t("web.connectAi.status.waitingFor", { label })}
      </p>
    );
  if (connection !== "expired") return null;
  return (
    <div className={styles.stack}>
      <p role="status">
        {t("web.connectAi.status.notConnectedYet", { label })}
      </p>
      <Button
        size={phone ? "touch" : "lg"}
        disabled={offline}
        onClick={onCheck}
      >
        {t("web.connectAi.status.checkConnection")}
      </Button>
    </div>
  );
}

/** A tool that's connected: the prompt to paste, and the way back to its message. */
function ConnectedBlock({
  label,
  messageTool,
  ...props
}: JoinFlowProps & {
  label?: string;
  code?: string;
  messageTool?: MessageToolId;
}) {
  const t = useTranslations();
  const { target, phone, offline, onShowMessage } = props;
  const toolLabel = label ?? props.tool?.label;
  return (
    <div className={styles.stack}>
      <JoinPrompt
        key={target.prompt}
        text={target.prompt}
        toolLabel={toolLabel}
        phone={phone}
        primary
        offline={offline}
        sheet
      />
      {messageTool && (
        <Button
          className={styles.quiet}
          size={phone ? "touch" : "lg"}
          variant="ghost"
          trailingIcon={ChevronRight}
          disabled={offline}
          onClick={() => {
            onShowMessage(messageTool);
          }}
        >
          {toolLabel
            ? t("web.connectAi.join.notConnectedHere", { tool: toolLabel })
            : showMessageLabel(t, messageTool)}
        </Button>
      )}
    </div>
  );
}

function MessagePanel({
  tool,
  ...props
}: JoinFlowProps & { tool: Extract<Tool, { kind: "message" }> }) {
  const { target, connection, phone, offline, onCheck, onConnectStart } = props;
  const connectedLine = useRef<HTMLParagraphElement>(null);
  if (connection === "linked")
    return (
      <ConnectedBlock
        {...props}
        plugin={undefined}
        label={tool.label}
        code={tool.id}
        messageTool={tool.id}
      />
    );
  const connected = connection === "connected";
  return (
    <div className={styles.stack}>
      <ConnectMessage
        key={`${tool.id}:${target.id}`}
        tool={tool.id}
        space={props.inSpace === false ? undefined : target.name}
        message={tool.message}
        byHand={tool.byHand}
        hideOtherWays
        connected={connected}
        shown={connection === "shown"}
        phone={phone}
        offline={offline}
        onCopied={onConnectStart}
        status={
          connected ? (
            <ConnectedLine
              status
              justConnected
              code={tool.id}
              label={tool.label}
              ref={connectedLine}
            />
          ) : (
            <WaitingStatus
              label={tool.label}
              connection={connection}
              phone={phone}
              offline={offline}
              onCheck={onCheck}
            />
          )
        }
      />
    </div>
  );
}

/** Claude's own steps, where the person adds the connector or asks their admin to. */
export function ClaudeConnect({
  tool,
  prompt,
  server,
  connection,
  phone,
  offline,
  navigation,
  onConnectStart,
  onAdmin,
  onCheck,
}: {
  tool: ChatTool;
  prompt: string;
  server: string;
  connection: ToolConnection;
  phone: boolean;
  offline: boolean;
  navigation: RouteNavigation & { released: ReadonlySet<string> };
  onConnectStart: () => void;
  onAdmin: () => void;
  onCheck: () => void;
}) {
  const t = useTranslations();
  const base = useContext(FrameWebBase);
  const { released } = navigation;
  const options = {
    params: { tool: tool.id === "claude-app" ? "claude" : tool.id },
  };
  const scope = { namespace: navigation.namespace, released };
  let address = allowedRouteHref(
    base,
    scope,
    tool.adminHref,
    "connector",
    options,
  );
  const input = server.trim();
  if (!address && input) {
    const serverBase = /^https?:\/\//iu.test(input)
      ? input
      : `https://${input}`;
    address = allowedRouteHref(
      serverBase,
      scope,
      tool.adminHref,
      "connector",
      options,
    );
  }
  const size = phone ? "touch" : "lg";
  if (connection === "admin" && isReleased("admin_links", released))
    return (
      <section className={styles.stack}>
        <p role="status">
          {t("web.connectAi.join.waitingForAdmin", { label: tool.label })}
        </p>
        <Button size={size} disabled={offline} onClick={onCheck}>
          {t("web.connectAi.status.checkConnection")}
        </Button>
        <AgentPromptCopy
          text={address ?? tool.adminHref}
          label={t("web.connectAi.join.copyLinkAgain")}
          failedLabel={t("web.connectAi.status.tryAgain")}
          size={size}
          disabled={offline}
        />
      </section>
    );
  return (
    <>
      <ClaudeSteps
        tool={tool}
        prompt={prompt}
        phone={phone}
        offline={offline}
        released={released}
        navigation={navigation}
        adminAddress={address}
        adminHref={
          routeIsVisible(navigation, "connector") ? address : undefined
        }
        onConnectStart={onConnectStart}
        onAdmin={onAdmin}
      />
      <WaitingStatus
        label={tool.label}
        connection={connection}
        phone={phone}
        offline={offline}
        showWhenReady={false}
        onCheck={onCheck}
      />
    </>
  );
}

function ChatPanel({ tool, ...props }: JoinFlowProps & { tool: ChatTool }) {
  const { connection, phone, offline } = props;
  if (connection === "connected" || connection === "linked")
    return (
      <ConnectedBlock
        {...props}
        plugin={undefined}
        label={tool.label}
        code={tool.id}
      />
    );
  if (!props.target.prompt) return <GettingMessage />;
  return (
    <div className={styles.stack}>
      <ClaudeConnect
        tool={tool}
        prompt={props.target.prompt}
        server={props.server}
        connection={connection}
        phone={phone}
        offline={offline}
        navigation={{ ...props.navigation, released: props.released }}
        onConnectStart={props.onConnectStart}
        onAdmin={props.onAdmin}
        onCheck={props.onCheck}
      />
    </div>
  );
}

function AddressPanel({
  tool,
  ...props
}: JoinFlowProps & { tool: Extract<Tool, { kind: "other" }> }) {
  const t = useTranslations();
  const { view, target, connection, phone, offline } = props;
  const connected = connection === "connected" || connection === "linked";
  const connectView = view === "connect";
  const label = tool.label;
  return (
    <Steps
      className={styles.joinSteps}
      steps={[
        {
          id: "connect",
          state: connected ? "done" : "current",
          title: t("web.connectAi.join.connectYourTool"),
          children: (
            <div className={styles.stack}>
              {connected ? (
                <ConnectedLine status label={tool.label} code={tool.id} />
              ) : (
                <>
                  <AddressStep
                    tool={tool}
                    phone={phone}
                    offline={offline}
                    navigation={{
                      ...props.navigation,
                      released: props.released,
                    }}
                    onConnectStart={props.onConnectStart}
                  />
                  <WaitingStatus
                    label={label}
                    connection={connection}
                    phone={phone}
                    offline={offline}
                    showWhenReady={false}
                    onCheck={props.onCheck}
                  />
                </>
              )}
              {connected && connectView && (
                <Button
                  size={phone ? "touch" : "lg"}
                  variant="primary"
                  disabled={offline}
                  onClick={() => {
                    props.onToolChange();
                    props.onViewChange("prompt");
                  }}
                >
                  {t("web.connectAi.join.continueToJoinPrompt")}
                </Button>
              )}
            </div>
          ),
        },
        {
          id: "join",
          state: connected ? "current" : "pending",
          title: t("web.connectAi.join.pasteJoinPrompt"),
          children: !connectView && (
            <div className={styles.stack}>
              <JoinPrompt
                key={target.prompt}
                text={target.prompt}
                phone={phone}
                primary={connected}
                offline={offline}
                sheet
              />
            </div>
          ),
        },
      ]}
    />
  );
}

function ToolPanel({ tool, ...props }: JoinFlowProps & { tool: Tool }) {
  const t = useTranslations();
  // The code and address on this page belong to this server alone.
  if (!(props.ownServer ?? true))
    return <p>{t("web.connectAi.join.otherServerHint")}</p>;
  if (tool.kind === "message") return <MessagePanel {...props} tool={tool} />;
  if (tool.kind === "chat") return <ChatPanel {...props} tool={tool} />;
  return <AddressPanel {...props} tool={tool} />;
}

function GettingMessage() {
  const t = useTranslations();
  return (
    <p className={styles.waiting} role="status">
      <Spinner size="md" />
      {t("web.connectAi.status.gettingMessage")}
    </p>
  );
}

function JoinReadError({
  error,
  phone,
  offline,
  onRetry,
}: {
  error: string;
  phone: boolean;
  offline: boolean;
  onRetry?: () => void;
}) {
  const t = useTranslations();
  return (
    <div className={styles.stack}>
      <p role="status">{error}</p>
      {onRetry && (
        <Button
          size={phone ? "touch" : "lg"}
          disabled={offline}
          onClick={onRetry}
        >
          {t("web.connectAi.status.tryAgain")}
        </Button>
      )}
    </div>
  );
}

export function JoinFlow(props: JoinFlowProps) {
  const t = useTranslations();
  const [otherOpen, setOtherOpen] = useState(false);
  const doneButton = useRef<HTMLButtonElement>(null);
  const {
    view,
    phone,
    offline,
    tool,
    tools,
    onToolChange,
    onClose,
    lifecycle,
    joined,
  } = props;
  if (joined) {
    const joinedTitle = t("web.connectAi.join.joinedSpace", {
      agent: joined.agentName,
      space: joined.spaceName,
    });
    return (
      <AgentPane
        title={joinedTitle}
        variant="join"
        hideHeader
        phone={phone}
        overlay={props.overlay}
        focusReturn={props.focusReturn}
        onClose={onClose}
        {...lifecycle}
      >
        <div className={styles.joinedCard}>
          <div className={styles.joinedHead}>
            <AgentMark
              name={joined.agentName}
              bareName={joined.agentName}
              harness={joined.harness}
              tone={joined.tone}
              badge="corner"
              size="lg"
              hideName
            />
            {phone || props.overlay ? (
              <DialogTitle className={styles.joinedTitle}>
                {joinedTitle}
              </DialogTitle>
            ) : (
              <h3 className={styles.joinedTitle}>{joinedTitle}</h3>
            )}
          </div>
          {joined.plugin && (
            <div className={styles.joinedPlugin}>
              <OfferedPlugin
                plugin={joined.plugin}
                phone={phone}
                offline={offline}
                showClose={false}
                returnFocus={doneButton}
              />
            </div>
          )}
          <Button
            ref={doneButton}
            className={styles.wide}
            size={phone ? "touch" : "lg"}
            variant="secondary"
            onClick={onClose}
          >
            {t("web.connectAi.join.done")}
          </Button>
        </div>
      </AgentPane>
    );
  }
  const connectView = view === "connect";
  const otherServer = !(props.ownServer ?? true);
  // A person already connected gets the prompt until they pick a tool or enter another server.
  const connectedPrompt =
    !otherServer && !connectView && !tool && props.connected;
  const linked = tools.find(({ id }) => id === props.connectedToolCode);
  const currentTool =
    linked ??
    (props.connectedToolCode && props.connectedTool
      ? { id: props.connectedToolCode, label: props.connectedTool }
      : undefined);
  const inSpace = props.inSpace ?? true;
  const showMessageExtras =
    !otherServer && !connectedPrompt && tool?.kind === "message";
  return (
    <AgentPane
      title={props.title ?? t("web.connectAi.join.addAgent")}
      variant={connectView ? "connect" : "join"}
      phone={phone}
      overlay={props.overlay}
      focusReturn={props.focusReturn}
      onClose={onClose}
      {...lifecycle}
    >
      <div className={styles.stack} data-phone={phone || undefined}>
        {connectedPrompt ? (
          <>
            <div className={styles.rowGroup}>
              {currentTool && (
                <ToolSelect
                  tools={tools}
                  tool={currentTool}
                  phone={phone}
                  offline={offline}
                  onToolChange={onToolChange}
                />
              )}
              {inSpace && <SpacePicker {...props} row />}
            </div>
            {props.error ? (
              <JoinReadError
                error={props.error}
                phone={phone}
                offline={offline}
                onRetry={props.onRetry}
              />
            ) : props.loading || !props.target.prompt ? (
              <GettingMessage />
            ) : (
              <ConnectedBlock
                {...props}
                label={props.connectedTool}
                code={props.connectedToolCode}
                messageTool={linked?.kind === "message" ? linked.id : undefined}
              />
            )}
          </>
        ) : (
          <>
            <div className={styles.rowGroup}>
              <ToolSelect
                tools={tools}
                tool={tool}
                phone={phone}
                offline={offline}
                onToolChange={onToolChange}
              />
              {inSpace && <SpacePicker {...props} row />}
            </div>
            {otherServer ? (
              <p>{t("web.connectAi.join.otherServerHint")}</p>
            ) : props.error ? (
              <JoinReadError
                error={props.error}
                phone={phone}
                offline={offline}
                onRetry={props.onRetry}
              />
            ) : props.loading || (tool && !props.target.prompt) ? (
              <GettingMessage />
            ) : (
              tool && <ToolPanel key={tool.id} {...props} tool={tool} />
            )}
          </>
        )}
        <Disclosure open={otherOpen || otherServer} onOpenChange={setOtherOpen}>
          <DisclosureTrigger variant="detail">
            {t("web.connectAi.join.otherWaysToConnect")}
          </DisclosureTrigger>
          <DisclosurePanel>
            <div className={styles.otherWays}>
              {showMessageExtras && tool.message && (
                <Disclosure>
                  <DisclosureTrigger variant="detail">
                    {t("web.connectAi.join.readTheMessage")}
                  </DisclosureTrigger>
                  <DisclosurePanel>
                    <div className={styles.message}>
                      <blockquote dir="ltr">{tool.message}</blockquote>
                    </div>
                  </DisclosurePanel>
                </Disclosure>
              )}
              {showMessageExtras &&
                (tool.byHand || tool.id === "antigravity") && (
                  <Disclosure>
                    <DisclosureTrigger variant="detail">
                      {t("web.connectAi.join.doItByHand")}
                    </DisclosureTrigger>
                    <DisclosurePanel>
                      {tool.id === "antigravity" && (
                        <ol className={styles.instructions}>
                          {messageSteps(t).map((step) => (
                            <li key={step}>{step}</li>
                          ))}
                        </ol>
                      )}
                      {tool.byHand && (
                        <ConnectSteps
                          step={tool.byHand}
                          onCopy={props.onConnectStart}
                        />
                      )}
                    </DisclosurePanel>
                  </Disclosure>
                )}
              <Disclosure defaultOpen={otherServer || undefined}>
                <DisclosureTrigger variant="detail">
                  {t("web.connectAi.join.useAnotherServer")}
                </DisclosureTrigger>
                <DisclosurePanel>
                  <label className={styles.field}>
                    {t("web.connectAi.join.serverAddress")}
                    <Input
                      dir="ltr"
                      value={props.server}
                      onChange={(event) => {
                        props.onServerChange(event.currentTarget.value);
                      }}
                      disabled={offline}
                    />
                  </label>
                </DisclosurePanel>
              </Disclosure>
            </div>
          </DisclosurePanel>
        </Disclosure>
      </div>
    </AgentPane>
  );
}
