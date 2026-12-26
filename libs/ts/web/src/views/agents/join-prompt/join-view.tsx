"use client";

import { useTranslations } from "#translator";
import type { OverlayLifecycle } from "../../../shell/overlay-presence";
import { Button, type ButtonProps } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import {
  CopyButton,
  type CopyButtonState,
  type CopyButtonProps,
} from "@lorebay/ui/copy-button";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Icon } from "@lorebay/ui/icon";
import { Input } from "@lorebay/ui/input";
import { Spinner } from "@lorebay/ui/spinner";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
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
import { Check, Copy, ChevronRight, Link2, Plug } from "lucide-react";
import {
  useContext,
  useEffect,
  useId,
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
  showMessageLabel,
  type MessageToolId,
} from "./connect-message";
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
      ? t("web.agents.joinControl.connectedClaudeCode")
      : justConnected && code === "codex"
        ? t("web.agents.joinControl.connectedCodex")
        : justConnected && code === "antigravity"
          ? t("web.agents.joinControl.connectedAntigravity")
          : code === "other" || !code || !label
            ? t("web.agents.joinControl.connected")
            : t("web.agents.joinControl.connectedTool", { tool: label });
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

export interface JoinFlowProps extends JoinCardProps {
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
  onOpenConnect?: () => void;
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
}: JoinCardProps) {
  const t = useTranslations();
  const label = useId();
  return (
    <div className={styles.field} data-phone={phone || undefined}>
      <span id={label}>{t("web.agents.join.space")}</span>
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
          <SelectContent sheetTitle={t("web.agents.join.space")}>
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

function PluginSuggestion({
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
  notNow: ReactNode;
  children?: ReactNode;
}) {
  const t = useTranslations();
  const brand = t("brand");
  const codex = tool === "codex";
  return (
    <div className={styles.plugin}>
      <p>
        {t.rich("web.agents.join.pluginSuggestionBody", {
          tool: codex ? "codex" : "claudeCode",
          strong: (chunks) => <strong>{chunks}</strong>,
        })}
      </p>
      <div className={styles.pluginActions} data-phone={phone || undefined}>
        <div className={styles.pluginCopy}>
          <AgentPromptCopy
            text={request}
            label={t("web.agents.join.copyRequest")}
            variant="secondary"
            size={phone ? "touch" : "lg"}
            disabled={offline}
          />
        </div>
        {notNow}
      </div>
      <p className={styles.hint}>
        {codex
          ? t("web.agents.join.pluginHintCodex", { brand })
          : t("web.agents.join.pluginHintClaudeCode", { brand })}
      </p>
      {children}
    </div>
  );
}

/** The suggestion with its “Not now”, which closes it until the page loads again. */
export function OfferedPlugin({
  plugin,
  phone,
  offline,
  returnFocus,
}: {
  plugin: PluginOffer;
  phone: boolean;
  offline: boolean;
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
        <Button
          size={phone ? "touch" : "lg"}
          variant="ghost"
          onClick={() => {
            returnFocus.current?.focus();
            plugin.onDismiss();
          }}
        >
          {t("web.agents.join.notNow")}
        </Button>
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
  const brand = t("brand");
  const size = phone ? "touch" : "sm";
  const suggested = t("web.agents.join.pluginSuggested");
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
              render={<Button size={phone ? "touch" : "lg"} variant="ghost" />}
            >
              {t("web.agents.join.notNow")}
            </PopoverClose>
          }
        >
          <p className={styles.hint}>
            {tool === "codex"
              ? t("web.agents.join.pluginAlreadyAddedCodex", { brand })
              : t("web.agents.join.pluginAlreadyAddedClaudeCode")}
          </p>
        </PluginSuggestion>
      </PopoverContent>
    </Popover>
  );
}

function JoinPrompt({
  text,
  primary = false,
  phone,
  offline,
  plugin,
}: {
  text?: string;
  primary?: boolean;
  phone: boolean;
  offline: boolean;
  plugin?: PluginOffer;
}) {
  const t = useTranslations();
  const label = useId();
  const field = useRef<HTMLQuoteElement>(null);
  const [feedback, setFeedback] = useState<CopyButtonState>("idle");
  if (!text) return null;
  return (
    <div className={styles.promptStack}>
      <div className={styles.field}>
        <span id={label}>{t("web.agents.join.prompt")}</span>
        <JoinPromptPreview previewRef={field} labelledBy={label}>
          {text}
        </JoinPromptPreview>
      </div>
      <CopyButton
        selectionRef={field}
        text={text}
        label={t("web.agents.join.copyPromptForAgent")}
        size={phone ? "touch" : "lg"}
        variant={primary ? "primary" : "secondary"}
        disabled={offline || !text}
        onResult={setFeedback}
        announce={false}
      />
      <p className={styles.hint} role="status">
        {feedback === "failed"
          ? t("web.agents.join.promptCopyFailed")
          : feedback === "copied"
            ? t("web.agents.join.promptCopied")
            : t("web.agents.join.promptPasteHint")}
      </p>
      {plugin && (
        <OfferedPlugin
          plugin={plugin}
          phone={phone}
          offline={offline}
          returnFocus={field}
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
      {t("web.agents.join.connectAnotherTool")}
      <Icon icon={ChevronRight} className={styles.quietChevron} />
    </Button>
  );
}

export function JoinCard(props: JoinCardProps) {
  const t = useTranslations();
  const {
    target,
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
        {t("web.agents.join.joinFromChat")}
      </h2>
      <SpacePicker {...props} />
      <Steps
        className={styles.joinSteps}
        steps={[
          {
            id: "connect",
            state: connected ? "done" : "current",
            title: t("web.agents.join.connectYourTool"),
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
                  {t("web.agents.join.connectTool")}
                </Button>
              </div>
            ),
          },
          {
            id: "join",
            state: connected ? "current" : "pending",
            title: t("web.agents.join.pasteJoinPrompt"),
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
                    plugin={props.plugin}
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
          label={t("web.agents.join.textToCopyByHand")}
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
          ? t("web.agents.join.copied")
          : state === "failed"
            ? t("web.agents.connectStatus.tryAgain")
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
            label={t("web.agents.join.textToCopyByHand")}
          />
          <Button size={size} variant="ghost" onClick={accept}>
            {t("web.agents.join.iCopiedIt")}
          </Button>
        </div>
      )}
      <OutcomeLine
        outcome={
          refusal
            ? {
                kind: "refused",
                message: t("web.agents.join.saveConnectionStepFailed"),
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
            {t("web.agents.join.more")}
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
  const size = phone ? "touch" : "lg";
  const promptLabel = useId();
  const promptText = useRef<HTMLQuoteElement>(null);
  const copy = (value: string, label: string) => (
    <CopyValue
      value={value}
      label={label}
      phone={phone}
      offline={offline}
      onCopied={onConnectStart}
    />
  );
  return (
    <section className={styles.stack}>
      {phone && <p>{t("web.agents.join.claudePhoneHint")}</p>}
      <ol className={styles.instructions}>
        {managed ? (
          <>
            <li>
              {t("web.agents.join.claudeManagedStep1")}
              {copy(tool.address, t("web.agents.join.copyAddress"))}
            </li>
            <li>
              {t.rich("web.agents.join.claudeManagedStep2", {
                brand,
                link: (chunks) => (
                  <VendorLink href="https://claude.ai/customize/connectors/yours">
                    {chunks}
                  </VendorLink>
                ),
              })}
            </li>
          </>
        ) : (
          <>
            <li>
              {t.rich("web.agents.join.claudeSelfStep1", {
                link: (chunks) => (
                  <VendorLink href="https://claude.ai/customize/connectors">
                    {chunks}
                  </VendorLink>
                ),
              })}
            </li>
            <li>
              {t("web.agents.join.claudeSelfStep2")}
              {copy(tool.name, t("web.agents.join.copyName"))}
              {copy(tool.address, t("web.agents.join.copyAddress"))}
            </li>
          </>
        )}
        <li>
          <span id={promptLabel}>
            {t("web.agents.join.claudeStep3", { brand })}
          </span>
          <JoinPromptPreview previewRef={promptText} labelledBy={promptLabel}>
            {prompt}
          </JoinPromptPreview>
          <CopyButton
            className={styles.wide}
            text={prompt}
            selectionRef={promptText}
            persistFailure
            label={t("web.agents.join.copyPrompt")}
            variant="primary"
            size={size}
            disabled={offline || !prompt}
            onResult={(result) => {
              if (result === "copied") onConnectStart();
            }}
          />
        </li>
      </ol>
      <Button
        className={styles.leftAction}
        size={size}
        variant="ghost"
        onClick={() => {
          setManaged(!managed);
        }}
      >
        {managed
          ? t("web.agents.join.manageSelf")
          : t("web.agents.join.manageCompany")}
      </Button>
      {managed && isReleased("admin_links", released) && (
        <>
          <ConnectionCopy
            key={adminAddress ?? tool.adminHref}
            value={adminAddress ?? tool.adminHref}
            label={t("web.agents.join.copyAdminLink")}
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
              {t("web.agents.join.openAdminInstructions")}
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
      <p>{t("web.agents.join.addressStepHint")}</p>
      <CopyValue
        value={tool.address}
        label={t("web.agents.join.copyAddress")}
        phone={phone}
        offline={offline}
        onCopied={onConnectStart}
      />
      <p>{t("web.agents.join.addressStepBrowser")}</p>
      {skillHref && isReleased("web", navigation.released) && (
        <p>
          {t.rich("web.agents.join.addressStepSkill", {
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
  onCheck,
}: {
  label: string;
  connection: ToolConnection;
  phone: boolean;
  offline: boolean;
  onCheck: () => void;
}) {
  const t = useTranslations();
  if (connection === "waiting")
    return (
      <p className={styles.waiting} role="status">
        <Spinner size="md" />
        {t("web.agents.connectStatus.waitingFor", { label })}
      </p>
    );
  if (connection !== "expired") return null;
  return (
    <div className={styles.stack}>
      <p role="status">
        {t("web.agents.connectStatus.notConnectedYet", { label })}
      </p>
      <Button
        size={phone ? "touch" : "lg"}
        disabled={offline}
        onClick={onCheck}
      >
        {t("web.agents.connectStatus.checkConnection")}
      </Button>
    </div>
  );
}

/** A tool that's connected: the prompt to paste, and the way back to its message. */
function ConnectedBlock({
  label,
  code,
  messageTool,
  ...props
}: JoinFlowProps & {
  label?: string;
  code?: string;
  messageTool?: MessageToolId;
}) {
  const t = useTranslations();
  const { target, phone, offline, onShowMessage } = props;
  return (
    <div className={styles.stack}>
      <ConnectedLine status label={label} code={code} />
      <SpacePicker {...props} />
      <JoinPrompt
        key={target.prompt}
        text={target.prompt}
        phone={phone}
        primary
        offline={offline}
        plugin={props.plugin}
      />
      {messageTool && (
        <Button
          className={styles.leftAction}
          size={phone ? "touch" : "lg"}
          variant="ghost"
          disabled={offline}
          onClick={() => {
            onShowMessage(messageTool);
          }}
        >
          {showMessageLabel(t, messageTool)}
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
  const plugin =
    (tool.id === "claude-code" || tool.id === "codex") &&
    (props.plugin?.tool ?? "claude-code") === tool.id
      ? props.plugin
      : undefined;
  if (connection === "linked")
    return (
      <ConnectedBlock
        {...props}
        plugin={plugin}
        label={tool.label}
        code={tool.id}
        messageTool={tool.id}
      />
    );
  const connected = connection === "connected";
  return (
    <div className={styles.stack}>
      <SpacePicker {...props} />
      <ConnectMessage
        key={`${tool.id}:${target.id}`}
        tool={tool.id}
        space={target.name}
        message={tool.message}
        byHand={tool.byHand}
        connected={connected}
        shown={connection === "shown"}
        phone={phone}
        offline={offline}
        onCopied={onConnectStart}
        status={
          connected ? (
            <>
              <ConnectedLine
                status
                justConnected
                code={tool.id}
                label={tool.label}
                ref={connectedLine}
              />
              {plugin && (
                <OfferedPlugin
                  plugin={plugin}
                  phone={phone}
                  offline={offline}
                  returnFocus={connectedLine}
                />
              )}
            </>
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
          {t("web.agents.join.waitingForAdmin", { label: tool.label })}
        </p>
        <Button size={size} disabled={offline} onClick={onCheck}>
          {t("web.agents.connectStatus.checkConnection")}
        </Button>
        <AgentPromptCopy
          text={address ?? tool.adminHref}
          label={t("web.agents.join.copyLinkAgain")}
          failedLabel={t("web.agents.connectStatus.tryAgain")}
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
      <SpacePicker {...props} />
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
          title: t("web.agents.join.connectYourTool"),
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
                  {t("web.agents.join.continueToJoinPrompt")}
                </Button>
              )}
            </div>
          ),
        },
        {
          id: "join",
          state: connected ? "current" : "pending",
          title: t("web.agents.join.pasteJoinPrompt"),
          children: !connectView && (
            <div className={styles.stack}>
              <SpacePicker {...props} />
              <JoinPrompt
                key={target.prompt}
                text={target.prompt}
                phone={phone}
                primary={connected}
                offline={offline}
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
    return <p>{t("web.agents.join.otherServerHint")}</p>;
  if (tool.kind === "message") return <MessagePanel {...props} tool={tool} />;
  if (tool.kind === "chat") return <ChatPanel {...props} tool={tool} />;
  return <AddressPanel {...props} tool={tool} />;
}

function GettingMessage() {
  const t = useTranslations();
  return (
    <p className={styles.waiting} role="status">
      <Spinner size="md" />
      {t("web.agents.connectStatus.gettingMessage")}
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
          {t("web.agents.connectStatus.tryAgain")}
        </Button>
      )}
    </div>
  );
}

export function JoinFlow(props: JoinFlowProps) {
  const t = useTranslations();
  const {
    view,
    namespace,
    phone,
    offline,
    tool,
    tools,
    onViewChange,
    onToolChange,
    onClose,
    lifecycle,
  } = props;
  const connectView = view === "connect";
  // A person already connected gets the prompt until they pick a tool.
  const connectedPrompt = !connectView && !tool && props.connected;
  const otherServer = tool !== undefined && !(props.ownServer ?? true);
  const linked = tools.find(({ id }) => id === props.connectedToolCode);
  return (
    <AgentPane
      title={
        connectView
          ? t("web.agents.join.connectTitle", {
              namespace: `\u2068${namespace}\u2069`,
            })
          : t("web.agents.join.copyJoinPrompt")
      }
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
            {props.error ? (
              <>
                <ConnectedLine
                  label={props.connectedTool}
                  code={props.connectedToolCode}
                />
                <SpacePicker {...props} />
                <JoinReadError
                  error={props.error}
                  phone={phone}
                  offline={offline}
                  onRetry={props.onRetry}
                />
              </>
            ) : props.loading || !props.target.prompt ? (
              <>
                <ConnectedLine
                  label={props.connectedTool}
                  code={props.connectedToolCode}
                />
                <SpacePicker {...props} />
                <GettingMessage />
              </>
            ) : (
              <ConnectedBlock
                {...props}
                label={props.connectedTool}
                code={props.connectedToolCode}
                messageTool={linked?.kind === "message" ? linked.id : undefined}
              />
            )}
            <ConnectAnother
              phone={phone}
              offline={offline}
              onClick={() => {
                if (props.onOpenConnect) {
                  props.onOpenConnect();
                } else {
                  onToolChange();
                  onViewChange("connect");
                }
              }}
            />
          </>
        ) : (
          <>
            {(!tool ||
              (!otherServer &&
                (props.error || props.loading || !props.target.prompt))) && (
              <SpacePicker {...props} />
            )}
            <ToolList {...props} />
            {otherServer ? (
              <ToolPanel key={tool.id} {...props} tool={tool} />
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
        {connectView && (
          <details className={styles.advanced}>
            <summary>{t("web.agents.join.useAnotherServer")}</summary>
            <label className={styles.field}>
              {t("web.agents.join.serverAddress")}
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
