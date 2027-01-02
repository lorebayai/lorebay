"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@lorebay/ui/dialog";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { FactList } from "@lorebay/ui/fact-list";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { IconButton } from "@lorebay/ui/icon-button";
import { Input } from "@lorebay/ui/input";
import { Link } from "@lorebay/ui/link";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Spinner } from "@lorebay/ui/spinner";
import { Steps } from "@lorebay/ui/steps";
import { ArrowLeft, ChevronLeft, ExternalLink, Plug } from "lucide-react";
import { useEffect, useId, useRef, useState, type Ref } from "react";
import { isReleased } from "../../../capabilities";
import { copyText } from "../../../shell/copy-text";
import {
  followRouteLink,
  routeIsVisible,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import { ConnectSteps } from "./connect-steps";
import { messageSteps, showMessageLabel } from "./connect-message";
import {
  AddressStep,
  AgentPromptCopy,
  JoinPromptPreview,
  type JoinFlowProps,
  type JoinTool,
} from "./join-view";
import styles from "./connect-agent-page.module.css";

export type ConnectAgentPageProps = Omit<
  JoinFlowProps,
  "overlay" | "lifecycle"
> & {
  onDone?: (agentId?: string) => void;
  onWatchJoin?: () => void;
};

function toolDetail(t: Translate, id: string): string | undefined {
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

function messageDone(t: Translate, id: string): string {
  switch (id) {
    case "claude-code":
      return t("web.connectAi.join.claudeCodeDone");
    case "antigravity":
      return t("web.connectAi.join.antigravityDone");
    default:
      return t("web.connectAi.join.codexDone");
  }
}

function breakableAddress(address: string) {
  const parts = address.split("/");
  return parts.map((part, index) => (
    <span key={`${String(index)}:${part}`}>
      {index > 0 && (
        <>
          /<wbr />
        </>
      )}
      {part}
    </span>
  ));
}

function ToolLogoInline({ id, label }: { id: string; label: string }) {
  if (id === "other") return <Plug size={28} aria-hidden="true" />;
  return (
    <span className={styles.toolLogo} aria-hidden="true">
      <HarnessLogo
        harness={id}
        namedBy={label}
        presentation="nested"
        variant="brand"
        size="title"
      />
    </span>
  );
}

function ToolOptionRow({ id, label }: { id: string; label: string }) {
  const t = useTranslations();
  const detail = toolDetail(t, id);
  const detailId = useId();
  return (
    <SelectItem
      value={id}
      label={label}
      aria-describedby={detail ? detailId : undefined}
    >
      <span className={styles.toolIdentity}>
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
            <span>{label}</span>
            <span className={styles.toolItemDetail} id={detailId}>
              {detail}
            </span>
          </span>
        ) : (
          <span>{label}</span>
        )}
      </span>
    </SelectItem>
  );
}

function CopyTealAction({
  text,
  label,
  ariaLabel,
  copiedLabel,
  disabled,
  onCopied,
  onFailed,
  ref,
}: {
  text: string;
  label: string;
  ariaLabel?: string;
  copiedLabel: string;
  disabled?: boolean;
  onCopied?: () => void;
  onFailed?: () => void;
  ref?: Ref<HTMLButtonElement>;
}) {
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  useEffect(() => {
    if (state !== "copied") return;
    const timer = window.setTimeout(() => {
      setState("idle");
    }, 2000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [state]);

  const handleClick = async () => {
    if (disabled || !text) return;
    try {
      await copyText(text);
      setState("copied");
      onCopied?.();
    } catch {
      setState("failed");
      onFailed?.();
    }
  };

  return (
    <button
      ref={ref}
      type="button"
      className={styles.tealAct}
      aria-label={ariaLabel}
      disabled={disabled || !text}
      onClick={() => void handleClick()}
    >
      {state === "copied" ? copiedLabel : label}
    </button>
  );
}

function ConnectTitle({
  tools,
  tool,
  targets,
  target,
  inSpace,
  phone,
  offline,
  onToolChange,
  onTargetChange,
}: {
  tools: readonly Pick<JoinTool, "id" | "label">[];
  tool?: Pick<JoinTool, "id" | "label">;
  targets: readonly { id: string; name: string }[];
  target: { id: string; name: string };
  inSpace: boolean;
  phone: boolean;
  offline: boolean;
  onToolChange: (id?: string) => void;
  onTargetChange: (id: string) => void;
}) {
  const t = useTranslations();
  const toolPicker = (
    <>
      {tool && <ToolLogoInline id={tool.id} label={tool.label} />}
      <Select
        value={tool?.id ?? null}
        disabled={offline}
        onValueChange={(value) => {
          if (value != null) onToolChange(value);
        }}
        presentation={phone ? "sheet" : "popover"}
      >
        <SelectTrigger
          variant="title"
          className={styles.titlePicker}
          aria-label={t("web.connectAi.join.tool")}
        >
          <SelectValue>
            {tool ? tool.label : t("web.connectAi.join.chooseTool")}
          </SelectValue>
        </SelectTrigger>
        <SelectContent wrap sheetTitle={t("web.connectAi.join.tool")}>
          <SelectList>
            {tools.map((item) => (
              <ToolOptionRow key={item.id} id={item.id} label={item.label} />
            ))}
          </SelectList>
        </SelectContent>
      </Select>
    </>
  );

  if (!inSpace) {
    return (
      <h1 className={styles.title}>
        {t.rich("web.connectAi.page.connectToolToFirstSpace", {
          tool: () => toolPicker,
          line: (chunks) => <span className={styles.titleLine}>{chunks}</span>,
        })}
      </h1>
    );
  }

  const spacePicker =
    targets.length > 1 ? (
      <Select
        value={target.id}
        disabled={offline}
        onValueChange={(value) => {
          if (value != null) onTargetChange(value);
        }}
        presentation={phone ? "sheet" : "popover"}
      >
        <SelectTrigger
          variant="title"
          className={styles.titlePicker}
          aria-label={t("web.connectAi.join.space")}
        >
          <SelectValue>{target.name}</SelectValue>
        </SelectTrigger>
        <SelectContent wrap sheetTitle={t("web.connectAi.join.space")}>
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
      <bdi>{target.name}</bdi>
    );

  return (
    <h1 className={styles.title}>
      {t.rich("web.connectAi.page.connectToolToSpace", {
        tool: () => toolPicker,
        space: () => spacePicker,
        line: (chunks) => <span className={styles.titleLine}>{chunks}</span>,
      })}
    </h1>
  );
}

function DoneView({
  props,
  joined,
  headingRef,
}: {
  props: ConnectAgentPageProps;
  joined: NonNullable<ConnectAgentPageProps["joined"]>;
  headingRef: React.RefObject<HTMLHeadingElement | null>;
}) {
  const t = useTranslations();
  const brand = t("brand");
  const { phone, offline, onClose, onDone } = props;
  const [pluginCopyFailed, setPluginCopyFailed] = useState(false);
  const [whatOpen, setWhatOpen] = useState(false);
  const starter = t("web.connectAi.page.starterQuestion");
  const title = joined.spaceName
    ? t("web.connectAi.page.agentInSpace", {
        agent: joined.agentName,
        space: joined.spaceName,
      })
    : t("web.connectAi.page.agentInOrg", {
        agent: joined.agentName,
        organization: props.namespace,
      });
  const codex = joined.plugin?.tool === "codex";
  const facts = joined.plugin
    ? [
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
      ]
    : [];

  return (
    <div className={styles.sheet}>
      <div className={styles.doneHead}>
        <AgentMark
          name={joined.agentName}
          bareName={joined.agentName}
          harness={joined.harness}
          tone={joined.tone}
          badge="corner"
          size="lg"
          hideName
        />
        <h1 className={styles.doneTitle} ref={headingRef} tabIndex={-1}>
          {title}
        </h1>
      </div>

      <div className={styles.donePromptBlock}>
        <p className={styles.askLabel}>
          {t("web.connectAi.page.askAgent", { agent: joined.agentName })}
        </p>
        <p className={styles.doneQuestion}>
          {t("web.connectAi.page.starterQuestionQuoted")}
        </p>
        <AgentPromptCopy
          className={styles.copyAction}
          text={starter}
          label={t("web.connectAi.page.copyShort")}
          copiedLabel={t("web.connectAi.join.copied")}
          variant="primary"
          size={phone ? "touch" : "lg"}
          hideIcon
          disabled={offline}
        />
      </div>

      {joined.plugin && (
        <div className={styles.donePluginBand}>
          <div className={styles.donePluginLine}>
            <p className={styles.donePluginSummary}>
              {t("web.connectAi.join.pluginSummary", {
                tool: codex ? "codex" : "claudeCode",
              })}
            </p>
            <div className={styles.donePluginLinks}>
              <CopyTealAction
                text={joined.plugin.request}
                label={t("web.connectAi.page.copyTheMessageAction")}
                copiedLabel={t("web.connectAi.join.copied")}
                disabled={offline}
                onFailed={() => {
                  setPluginCopyFailed(true);
                }}
              />
              {!phone ? (
                <button
                  type="button"
                  className={styles.readLinkSmall}
                  aria-expanded={whatOpen}
                  onClick={() => {
                    setWhatOpen(!whatOpen);
                  }}
                >
                  {t("web.connectAi.join.pluginWhatItDoes")}
                </button>
              ) : (
                <Dialog presentation="sheet">
                  <DialogTrigger
                    render={
                      <button type="button" className={styles.readLinkSmall} />
                    }
                  >
                    {t("web.connectAi.join.pluginWhatItDoes")}
                  </DialogTrigger>
                  <DialogBackdrop />
                  <DialogContent layout="divided">
                    <DialogHeader>
                      <DialogTitle>
                        {t("web.connectAi.join.pluginWhatItDoes")}
                      </DialogTitle>
                    </DialogHeader>
                    <DialogBody>
                      <div className={styles.donePluginDetails}>
                        <FactList variant="sheet" facts={facts} />
                        <p className={styles.claudeHint}>
                          {codex
                            ? t("web.connectAi.join.pluginAlreadyAddedCodex", {
                                brand,
                              })
                            : t(
                                "web.connectAi.join.pluginAlreadyAddedClaudeCode",
                              )}
                        </p>
                      </div>
                    </DialogBody>
                    <DialogFooter>
                      <DialogClose
                        render={<Button variant="secondary" size="touch" />}
                      >
                        {t("web.connectAi.join.back")}
                      </DialogClose>
                    </DialogFooter>
                  </DialogContent>
                </Dialog>
              )}
            </div>
          </div>
          {!phone && whatOpen && (
            <div className={styles.donePluginDetails}>
              <FactList variant="sheet" facts={facts} />
              <p className={styles.claudeHint}>
                {codex
                  ? t("web.connectAi.join.pluginAlreadyAddedCodex", { brand })
                  : t("web.connectAi.join.pluginAlreadyAddedClaudeCode")}
              </p>
            </div>
          )}
          {pluginCopyFailed && (
            <ManualCopy
              value={joined.plugin.request}
              label={t("web.connectAi.join.textToCopyByHand")}
            />
          )}
        </div>
      )}

      <Button
        className={styles.doneButton}
        size={phone ? "touch" : "lg"}
        variant="secondary"
        onClick={() => {
          if (onDone) onDone(joined.agentId);
          else onClose();
        }}
      >
        {t("web.connectAi.join.done")}
      </Button>
    </div>
  );
}

function MessageStepsBody({
  props,
  tool,
  showMessage,
  setShowMessage,
  copyFailed,
  setCopyFailed,
}: {
  props: ConnectAgentPageProps;
  tool: Extract<JoinTool, { kind: "message" }>;
  showMessage: boolean;
  setShowMessage: (open: boolean) => void;
  copyFailed: boolean;
  setCopyFailed: (failed: boolean) => void;
}) {
  const t = useTranslations();
  const brand = t("brand");
  const { connection, phone, offline, onConnectStart, onCheck } = props;
  const isWaiting = connection === "waiting";
  const isExpired = connection === "expired";
  const isConnected = connection === "connected";
  const isShown = connection === "shown";
  const message = tool.message ?? "";
  const copyAgainRef = useRef<HTMLButtonElement>(null);
  const wasWaiting = useRef(isWaiting);

  useEffect(() => {
    if (isWaiting && !wasWaiting.current) {
      copyAgainRef.current?.focus({ preventScroll: true });
    }
    wasWaiting.current = isWaiting;
  }, [isWaiting]);

  const step2Title =
    tool.id === "claude-code"
      ? t("web.connectAi.page.claudeCodeStep2")
      : tool.id === "antigravity"
        ? t("web.connectAi.page.antigravityStep2Short")
        : isWaiting || isExpired
          ? t("web.connectAi.page.pasteItInTool", { tool: tool.label })
          : t("web.connectAi.page.pasteInTool", { tool: tool.label });
  const step3Title =
    tool.id === "claude-code"
      ? t("web.connectAi.page.claudeCodeStep3")
      : tool.id === "antigravity"
        ? t("web.connectAi.page.antigravityStep3Short")
        : t("web.connectAi.page.signInPressConnect", { brand });

  if (isConnected) {
    if (tool.id !== "codex") {
      return (
        <div className={styles.sheetHead}>
          <p className={styles.titleLead} role="status" aria-live="polite">
            {tool.id === "claude-code"
              ? t("web.connectAi.page.connectedClaudeCodeLine")
              : t("web.connectAi.page.connectedAntigravityLine")}
          </p>
          {message && (
            <CopyButton
              className={styles.copyAction}
              text={message}
              label={t("web.connectAi.join.copyMessageAgain")}
              copiedLabel={t("web.connectAi.join.copied")}
              variant="secondary"
              size={phone ? "touch" : "lg"}
              hideIcon
              disabled={offline}
              onResult={(result) => {
                setCopyFailed(result === "failed");
                if (result === "copied") props.onWatchJoin?.();
              }}
            />
          )}
          {copyFailed && message && (
            <ManualCopy
              value={message}
              label={t("web.connectAi.join.textToCopyByHand")}
            />
          )}
        </div>
      );
    }
    return (
      <Steps
        steps={[
          {
            id: "copy-again",
            state: "current",
            title: t("web.connectAi.page.copyMessageAgainTitle"),
            children: (
              <>
                <div className={styles.primaryActions}>
                  <CopyButton
                    className={styles.copyAction}
                    text={message}
                    label={t("web.connectAi.page.copyShort")}
                    copiedLabel={t("web.connectAi.join.copied")}
                    variant="primary"
                    size={phone ? "touch" : "lg"}
                    hideIcon
                    disabled={offline || !message}
                    onResult={(result) => {
                      setCopyFailed(result === "failed");
                      if (result === "copied") props.onWatchJoin?.();
                    }}
                  />
                </div>
                {copyFailed && message && (
                  <ManualCopy
                    value={message}
                    label={t("web.connectAi.join.textToCopyByHand")}
                  />
                )}
              </>
            ),
          },
          {
            id: "new-chat",
            state: "pending",
            title: t("web.connectAi.page.startNewChat", { tool: tool.label }),
          },
          {
            id: "paste-again",
            state: "pending",
            title: t("web.connectAi.page.pasteAgain"),
          },
        ]}
      />
    );
  }

  return (
    <>
      <Steps
        steps={[
          {
            id: "copy",
            state: isWaiting || isExpired ? "done" : "current",
            title:
              isWaiting || isExpired ? (
                <span className={styles.doneHeadingRow}>
                  <span>{t("web.connectAi.page.messageCopied")}</span>
                  <CopyTealAction
                    ref={copyAgainRef}
                    text={message}
                    label={t("web.connectAi.page.copyAgain")}
                    copiedLabel={t("web.connectAi.join.copied")}
                    disabled={offline || !message}
                    onCopied={onConnectStart}
                    onFailed={() => {
                      setCopyFailed(true);
                      setShowMessage(true);
                    }}
                  />
                </span>
              ) : (
                t("web.connectAi.page.copyTheMessageTitle")
              ),
            children:
              isWaiting || isExpired ? (
                copyFailed && message ? (
                  <ManualCopy
                    value={message}
                    label={t("web.connectAi.join.textToCopyByHand")}
                  />
                ) : undefined
              ) : (
                <>
                  <div className={styles.primaryActions}>
                    <CopyButton
                      className={styles.copyAction}
                      text={message}
                      label={t("web.connectAi.page.copyShort")}
                      copiedLabel={t("web.connectAi.join.copied")}
                      variant="primary"
                      size={phone ? "touch" : "lg"}
                      hideIcon
                      disabled={offline || !message}
                      onResult={(result) => {
                        if (result === "failed") {
                          setCopyFailed(true);
                          setShowMessage(true);
                        } else {
                          setCopyFailed(false);
                          onConnectStart();
                        }
                      }}
                    />
                    {message && (
                      <button
                        type="button"
                        className={styles.readLink}
                        aria-expanded={showMessage}
                        onClick={() => {
                          setShowMessage(!showMessage);
                        }}
                      >
                        {t("web.connectAi.join.readTheMessage")}
                      </button>
                    )}
                  </div>
                  {showMessage && message && (
                    <blockquote className={styles.messageBox} dir="ltr">
                      {message}
                    </blockquote>
                  )}
                  {copyFailed && message && (
                    <ManualCopy
                      value={message}
                      label={t("web.connectAi.join.textToCopyByHand")}
                    />
                  )}
                </>
              ),
          },
          {
            id: "paste",
            state: isWaiting || isExpired ? "current" : "pending",
            title: step2Title,
            children: isWaiting ? (
              <p
                className={styles.waitingLine}
                role="status"
                aria-live="polite"
              >
                <span className={styles.waitDot} aria-hidden="true" />
                {t("web.connectAi.page.waitingForTool", { tool: tool.label })}
              </p>
            ) : isExpired ? (
              <div className={styles.errorBox}>
                <p className={styles.waitingLine} role="status">
                  {t("web.connectAi.status.notConnectedYet", {
                    label: tool.label,
                  })}
                </p>
                <Button
                  size={phone ? "touch" : "lg"}
                  variant="secondary"
                  disabled={offline}
                  onClick={onCheck}
                >
                  {t("web.connectAi.status.checkConnection")}
                </Button>
              </div>
            ) : undefined,
          },
          {
            id: "connect",
            state: "pending",
            title: step3Title,
          },
        ]}
      />
      {isShown && (
        <p className={styles.claudeHint}>{messageDone(t, tool.id)}</p>
      )}
    </>
  );
}

function ClaudeStepsBody({
  props,
  tool,
  managed,
  copyFailed,
  setCopyFailed,
  navigation,
}: {
  props: ConnectAgentPageProps;
  tool: Extract<JoinTool, { kind: "chat" }>;
  managed: boolean;
  copyFailed: boolean;
  setCopyFailed: (failed: boolean) => void;
  navigation: RouteNavigation;
}) {
  const t = useTranslations();
  const brand = t("brand");
  const {
    connection,
    phone,
    offline,
    released,
    target,
    onConnectStart,
    onAdmin,
    onCheck,
  } = props;
  const prompt = target.prompt ?? "";
  const [nameFailed, setNameFailed] = useState(false);
  const [addrFailed, setAddrFailed] = useState(false);
  const [adminLinkFailed, setAdminLinkFailed] = useState(false);
  const isWaiting = connection === "waiting";
  const isExpired = connection === "expired";
  const isConnected = connection === "connected";

  if (connection === "admin" && isReleased("admin_links", released)) {
    return (
      <div className={styles.errorBox}>
        <p className={styles.titleLead} role="status" aria-live="polite">
          {t("web.connectAi.join.waitingForAdmin", { label: tool.label })}
        </p>
        <div className={styles.primaryActions}>
          <Button
            size={phone ? "touch" : "lg"}
            variant="primary"
            disabled={offline}
            onClick={onCheck}
          >
            {t("web.connectAi.status.checkConnection")}
          </Button>
          <AgentPromptCopy
            text={tool.adminHref}
            label={t("web.connectAi.join.copyLinkAgain")}
            variant="secondary"
            size={phone ? "touch" : "lg"}
            hideIcon
            disabled={offline}
          />
        </div>
        {tool.note && <p className={styles.claudeHint}>{tool.note}</p>}
      </div>
    );
  }

  return (
    <>
      <Steps
        steps={[
          {
            id: "open",
            state: isConnected ? "done" : "current",
            title: managed
              ? t("web.connectAi.page.claudeManagedStep1Title", { brand })
              : t("web.connectAi.page.openClaudeConnectors"),
            children: (
              <>
                {phone && !isConnected && (
                  <p className={styles.claudeHint}>
                    {t("web.connectAi.page.claudePhoneDesktopHint")}
                  </p>
                )}
                {managed && !isConnected ? (
                  <div className={styles.errorBox}>
                    <p className={styles.titleLead}>
                      {t("web.connectAi.join.claudeManagedStep1")}
                    </p>
                    {isReleased("admin_links", released) && (
                      <div className={styles.primaryActions}>
                        <CopyButton
                          className={styles.copyAction}
                          text={tool.adminHref}
                          label={t("web.connectAi.join.copyAdminLink")}
                          copiedLabel={t("web.connectAi.join.copied")}
                          variant="primary"
                          size={phone ? "touch" : "lg"}
                          hideIcon
                          disabled={offline}
                          onResult={(result) => {
                            if (result === "copied") {
                              setAdminLinkFailed(false);
                              onAdmin();
                            } else {
                              setAdminLinkFailed(true);
                            }
                          }}
                        />
                        {routeIsVisible(navigation, "connector") && (
                          <Link
                            href={tool.adminHref}
                            onClick={(event) => {
                              followRouteLink(
                                event,
                                tool.adminHref,
                                navigation.onNavigate,
                              );
                            }}
                          >
                            {t("web.connectAi.join.openAdminInstructions")}
                          </Link>
                        )}
                      </div>
                    )}
                    {adminLinkFailed && isReleased("admin_links", released) && (
                      <div
                        className={styles.errorBox}
                        onCopy={(event) => {
                          if (
                            event.currentTarget.ownerDocument
                              .getSelection()
                              ?.toString() === tool.adminHref
                          ) {
                            onAdmin();
                          }
                        }}
                      >
                        <ManualCopy
                          value={tool.adminHref}
                          label={t("web.connectAi.join.textToCopyByHand")}
                        />
                        <Button
                          size={phone ? "touch" : "lg"}
                          variant="ghost"
                          disabled={offline}
                          onClick={onAdmin}
                        >
                          {t("web.connectAi.join.iCopiedIt")}
                        </Button>
                      </div>
                    )}
                  </div>
                ) : !isConnected ? (
                  <>
                    <Button
                      className={styles.copyAction}
                      size={phone ? "touch" : "lg"}
                      variant="primary"
                      trailingIcon={ExternalLink}
                      render={
                        <a
                          href="https://claude.ai/customize/connectors"
                          target="_blank"
                          rel="noreferrer"
                          onClick={() => {
                            onConnectStart();
                          }}
                        />
                      }
                    >
                      {t("web.connectAi.page.openClaude")}
                    </Button>
                    {isWaiting && (
                      <p
                        className={styles.waitingLine}
                        role="status"
                        aria-live="polite"
                      >
                        <span className={styles.waitDot} aria-hidden="true" />
                        {t("web.connectAi.page.waitingForTool", {
                          tool: tool.label,
                        })}
                      </p>
                    )}
                    {isExpired && (
                      <div className={styles.errorBox}>
                        <p className={styles.waitingLine} role="status">
                          {t("web.connectAi.status.notConnectedYet", {
                            label: tool.label,
                          })}
                        </p>
                        <Button
                          size={phone ? "touch" : "lg"}
                          variant="secondary"
                          disabled={offline}
                          onClick={onCheck}
                        >
                          {t("web.connectAi.status.checkConnection")}
                        </Button>
                      </div>
                    )}
                  </>
                ) : undefined}
              </>
            ),
          },
          {
            id: "add",
            state: isConnected ? "done" : "pending",
            title: managed
              ? t.rich("web.connectAi.join.claudeManagedStep2", {
                  brand,
                  link: (chunks) => (
                    <Link
                      href="https://claude.ai/customize/connectors/yours"
                      target="_blank"
                      rel="noreferrer"
                    >
                      {chunks}
                    </Link>
                  ),
                })
              : t("web.connectAi.page.claudeStep2Title"),
            children: (
              <div className={styles.claudeFacts}>
                <div className={styles.claudeFactRow}>
                  <span className={styles.claudeFactLabel}>
                    {t("web.connectAi.join.name")}
                  </span>
                  <p className={styles.claudeFactValue}>{tool.name}</p>
                  <CopyTealAction
                    text={tool.name}
                    label={t("web.connectAi.page.copyShort")}
                    ariaLabel={t("web.connectAi.join.copyName")}
                    copiedLabel={t("web.connectAi.join.copied")}
                    disabled={offline}
                    onCopied={onConnectStart}
                    onFailed={() => {
                      setNameFailed(true);
                    }}
                  />
                </div>
                {nameFailed && (
                  <ManualCopy
                    value={tool.name}
                    label={t("web.connectAi.join.textToCopyByHand")}
                  />
                )}
                <div className={styles.claudeFactRow}>
                  <span className={styles.claudeFactLabel}>
                    {t("web.connectAi.join.address")}
                  </span>
                  <p className={styles.claudeFactValue} dir="ltr">
                    {breakableAddress(tool.address)}
                  </p>
                  <CopyTealAction
                    text={tool.address}
                    label={t("web.connectAi.page.copyShort")}
                    ariaLabel={t("web.connectAi.join.copyAddress")}
                    copiedLabel={t("web.connectAi.join.copied")}
                    disabled={offline}
                    onCopied={onConnectStart}
                    onFailed={() => {
                      setAddrFailed(true);
                    }}
                  />
                </div>
                {addrFailed && (
                  <ManualCopy
                    value={tool.address}
                    label={t("web.connectAi.join.textToCopyByHand")}
                  />
                )}
              </div>
            ),
          },
          {
            id: "paste",
            state: isConnected ? "current" : "pending",
            title: isConnected ? (
              t("web.connectAi.page.claudeStep3Inline", { brand })
            ) : (
              <span className={styles.claudeStep3Row}>
                <span>
                  {t("web.connectAi.page.claudeStep3Inline", { brand })}
                </span>
                <CopyTealAction
                  text={prompt}
                  label={t("web.connectAi.page.copyTheMessageAction")}
                  copiedLabel={t("web.connectAi.join.copied")}
                  disabled={offline || !prompt}
                  onCopied={onConnectStart}
                  onFailed={() => {
                    setCopyFailed(true);
                  }}
                />
              </span>
            ),
            children: (
              <>
                {isConnected && prompt && (
                  <CopyButton
                    className={styles.copyAction}
                    text={prompt}
                    label={t("web.connectAi.page.copyShort")}
                    copiedLabel={t("web.connectAi.join.copied")}
                    variant="primary"
                    size={phone ? "touch" : "lg"}
                    hideIcon
                    disabled={offline}
                    onResult={(result) => {
                      setCopyFailed(result === "failed");
                      if (result === "copied") props.onWatchJoin?.();
                    }}
                  />
                )}
                {copyFailed && prompt && (
                  <ManualCopy
                    value={prompt}
                    label={t("web.connectAi.join.textToCopyByHand")}
                  />
                )}
              </>
            ),
          },
        ]}
      />
      {tool.note && <p className={styles.claudeHint}>{tool.note}</p>}
    </>
  );
}

function OtherToolStepsBody({
  props,
  tool,
  navigation,
}: {
  props: ConnectAgentPageProps;
  tool: Extract<JoinTool, { kind: "other" }>;
  navigation: RouteNavigation;
}) {
  const t = useTranslations();
  const { connection, phone, offline, target, onConnectStart, onCheck } = props;
  const isConnected = connection === "connected";
  const isWaiting = connection === "waiting";
  const isExpired = connection === "expired";
  const prompt = target.prompt ?? "";
  const [copyFailed, setCopyFailed] = useState(false);

  return (
    <Steps
      steps={[
        {
          id: "address",
          state: isConnected ? "done" : "current",
          title: t("web.connectAi.join.connectYourTool"),
          children: isConnected ? undefined : (
            <>
              <AddressStep
                tool={tool}
                phone={phone}
                offline={offline}
                navigation={navigation}
                onConnectStart={onConnectStart}
              />
              {isWaiting && (
                <p
                  className={styles.waitingLine}
                  role="status"
                  aria-live="polite"
                >
                  <span className={styles.waitDot} aria-hidden="true" />
                  {t("web.connectAi.page.waitingForTool", { tool: tool.label })}
                </p>
              )}
              {isExpired && (
                <div className={styles.errorBox}>
                  <p className={styles.waitingLine} role="status">
                    {t("web.connectAi.status.notConnectedYet", {
                      label: tool.label,
                    })}
                  </p>
                  <Button
                    size={phone ? "touch" : "lg"}
                    variant="secondary"
                    disabled={offline}
                    onClick={onCheck}
                  >
                    {t("web.connectAi.status.checkConnection")}
                  </Button>
                </div>
              )}
            </>
          ),
        },
        {
          id: "paste",
          state: isConnected ? "current" : "pending",
          title: t("web.connectAi.join.pasteJoinPrompt"),
          children: prompt ? (
            <div className={styles.promptStack}>
              <JoinPromptPreview previewRef={null}>{prompt}</JoinPromptPreview>
              <CopyButton
                className={styles.copyAction}
                text={prompt}
                label={t("web.connectAi.join.copyPromptForAgent")}
                copiedLabel={t("web.connectAi.join.copied")}
                variant={isConnected ? "primary" : "secondary"}
                size={phone ? "touch" : "lg"}
                hideIcon
                disabled={offline}
                onResult={(result) => {
                  setCopyFailed(result === "failed");
                  if (result === "copied") props.onWatchJoin?.();
                }}
              />
              {copyFailed && (
                <ManualCopy
                  value={prompt}
                  label={t("web.connectAi.join.textToCopyByHand")}
                />
              )}
            </div>
          ) : undefined,
        },
      ]}
    />
  );
}

export function ConnectAgentPage(props: ConnectAgentPageProps) {
  const t = useTranslations();
  const {
    tools,
    tool,
    targets,
    target,
    inSpace = true,
    connection,
    joined,
    phone,
    offline,
    ownServer = true,
    error,
    loading,
    onRetry,
    onToolChange,
    onTargetChange,
    onShowMessage,
    onServerChange,
    onClose,
    released,
  } = props;
  const navigation: RouteNavigation = {
    ...(props.navigation ?? {}),
    released,
  };
  const [showMessage, setShowMessage] = useState(false);
  const [copyFailed, setCopyFailed] = useState(false);
  const [otherOpen, setOtherOpen] = useState(false);
  const [managed, setManaged] = useState(false);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const messagePreviewRef = useRef<HTMLQuoteElement>(null);

  useEffect(() => {
    if (joined || connection === "connected") {
      headingRef.current?.focus({ preventScroll: true });
    }
  }, [joined, connection]);

  const backLabel = t("web.connectAi.page.backToMyAgents");
  const header = phone ? (
    <header className={styles.phoneHeader}>
      <IconButton
        className={styles.phoneBackButton}
        icon={ArrowLeft}
        size="touch"
        label={backLabel}
        onClick={onClose}
      />
      <span className={styles.phoneBackLabel}>{backLabel}</span>
    </header>
  ) : (
    <button type="button" className={styles.backLink} onClick={onClose}>
      <ChevronLeft size={16} aria-hidden="true" />
      {backLabel}
    </button>
  );

  if (joined) {
    return (
      <section
        className={styles.page}
        data-phone={phone || undefined}
        data-phone-header={phone ? "" : undefined}
        data-phone-no-dock={phone ? "" : undefined}
        data-phone-bleed={phone ? "" : undefined}
      >
        {header}
        <DoneView props={props} joined={joined} headingRef={headingRef} />
      </section>
    );
  }

  const isConnectedHeading = connection === "connected" && tool !== undefined;
  const isLinkedPrompt = connection === "linked" && ownServer;
  const showClaudeManage =
    ownServer &&
    tool?.kind === "chat" &&
    !isLinkedPrompt &&
    connection !== "connected" &&
    connection !== "admin";

  return (
    <section
      className={styles.page}
      data-phone={phone || undefined}
      data-phone-header={phone ? "" : undefined}
      data-phone-no-dock={phone ? "" : undefined}
      data-phone-bleed={phone ? "" : undefined}
    >
      {header}
      <div className={styles.sheet}>
        <div className={styles.sheetHead}>
          {isConnectedHeading ? (
            <>
              <h1
                className={styles.titleConnected}
                ref={headingRef}
                tabIndex={-1}
              >
                <ToolLogoInline id={tool.id} label={tool.label} />
                {t("web.connectAi.page.connectedTitle", { tool: tool.label })}
              </h1>
              {tool.kind === "message" && tool.id === "codex" && (
                <p
                  className={styles.titleLead}
                  role="status"
                  aria-live="polite"
                >
                  {t("web.connectAi.page.connectedCodexLine", {
                    brand: t("brand"),
                  })}
                </p>
              )}
              {tool.kind === "other" && (
                <p
                  className={styles.titleLead}
                  role="status"
                  aria-live="polite"
                >
                  {t("web.connectAi.page.connectedOtherLine", {
                    tool: tool.label,
                  })}
                </p>
              )}
            </>
          ) : (
            <>
              <ConnectTitle
                tools={tools}
                tool={tool}
                targets={targets}
                target={target}
                inSpace={inSpace}
                phone={phone}
                offline={offline}
                onToolChange={(id) => {
                  setShowMessage(false);
                  setCopyFailed(false);
                  setManaged(false);
                  onToolChange(id);
                }}
                onTargetChange={onTargetChange}
              />
              {!inSpace && tool && (
                <p className={styles.titleLead}>
                  {t("web.connectAi.page.toolSetsItUp", { tool: tool.label })}
                </p>
              )}
            </>
          )}
        </div>

        {!ownServer ? (
          <p className={styles.titleLead}>
            {t("web.connectAi.join.otherServerHint")}
          </p>
        ) : error ? (
          <div className={styles.errorBox}>
            <p className={styles.titleLead} role="status">
              {error}
            </p>
            {onRetry && (
              <Button
                size={phone ? "touch" : "lg"}
                variant="secondary"
                disabled={offline}
                onClick={onRetry}
              >
                {t("web.connectAi.status.tryAgain")}
              </Button>
            )}
          </div>
        ) : loading || (tool && !target.prompt) ? (
          <p className={styles.loadingLine} role="status">
            <Spinner size="md" />
            {t("web.connectAi.status.gettingMessage")}
          </p>
        ) : isLinkedPrompt ? (
          <div className={styles.donePromptBlock}>
            {tool?.kind === "message" && (
              <p className={styles.titleLead}>
                {t("web.connectAi.page.pasteIntoNewChat", {
                  tool: tool.label,
                })}
              </p>
            )}
            {target.prompt && (
              <>
                <JoinPromptPreview previewRef={messagePreviewRef}>
                  {target.prompt}
                </JoinPromptPreview>
                <CopyButton
                  className={styles.copyAction}
                  text={target.prompt}
                  label={t("web.connectAi.join.copyPromptForAgent")}
                  copiedLabel={t("web.connectAi.join.copied")}
                  variant="primary"
                  size={phone ? "touch" : "lg"}
                  hideIcon
                  disabled={offline}
                  onResult={(result) => {
                    setCopyFailed(result === "failed");
                    if (result === "copied") props.onWatchJoin?.();
                  }}
                />
                {copyFailed && (
                  <ManualCopy
                    value={target.prompt}
                    label={t("web.connectAi.join.textToCopyByHand")}
                  />
                )}
              </>
            )}
            {tool?.kind === "message" && (
              <button
                type="button"
                className={styles.readLink}
                disabled={offline}
                onClick={() => {
                  onShowMessage(tool.id);
                }}
              >
                {showMessageLabel(t, tool.id)}
              </button>
            )}
          </div>
        ) : tool?.kind === "message" ? (
          <MessageStepsBody
            props={props}
            tool={tool}
            showMessage={showMessage}
            setShowMessage={setShowMessage}
            copyFailed={copyFailed}
            setCopyFailed={setCopyFailed}
          />
        ) : tool?.kind === "chat" ? (
          <ClaudeStepsBody
            props={props}
            tool={tool}
            managed={managed}
            copyFailed={copyFailed}
            setCopyFailed={setCopyFailed}
            navigation={navigation}
          />
        ) : tool?.kind === "other" ? (
          <OtherToolStepsBody
            props={props}
            tool={tool}
            navigation={navigation}
          />
        ) : null}

        <div
          className={styles.footerRow}
          data-has-manage={showClaudeManage || undefined}
        >
          {showClaudeManage && (
            <button
              type="button"
              className={styles.readLink}
              onClick={() => {
                setManaged(!managed);
              }}
            >
              {managed
                ? t("web.connectAi.join.manageSelf")
                : t("web.connectAi.join.manageCompany")}
            </button>
          )}
          <Disclosure
            open={otherOpen || !ownServer}
            onOpenChange={setOtherOpen}
          >
            <DisclosureTrigger variant="detail">
              {t("web.connectAi.join.otherWaysToConnect")}
            </DisclosureTrigger>
            <DisclosurePanel>
              <div className={styles.otherWaysBody}>
                {ownServer &&
                  tool?.kind === "message" &&
                  tool.id === "antigravity" && (
                    <ol className={styles.instructions}>
                      {messageSteps(t).map((step) => (
                        <li key={step}>{step}</li>
                      ))}
                    </ol>
                  )}
                {ownServer && tool?.kind === "message" && tool.byHand && (
                  <Disclosure>
                    <DisclosureTrigger variant="detail">
                      {t("web.connectAi.join.doItByHand")}
                    </DisclosureTrigger>
                    <DisclosurePanel>
                      <ConnectSteps
                        step={tool.byHand}
                        onCopy={props.onConnectStart}
                      />
                    </DisclosurePanel>
                  </Disclosure>
                )}
                <Disclosure defaultOpen={!ownServer || undefined}>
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
                          onServerChange(event.currentTarget.value);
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
      </div>
    </section>
  );
}
