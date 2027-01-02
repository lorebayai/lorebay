"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import { useFormats } from "@lorebay/ui/format";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Link } from "@lorebay/ui/link";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { ChevronRight } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { copyText } from "../../../shell/copy-text";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import { PluginHint } from "../join-prompt/join-view";
import { useBlockedTaskLabel } from "./agent-status-task";
import type { AgentFinishedTaskItem, AgentRecord } from "./model";
import styles from "./my-agents-view.module.css";

export type ConnectToolChoice = {
  id: string;
  label: string;
};

export function AgentToolPickerCard({
  namespace,
  tools,
  phone,
  offline,
  onSelectTool,
  createSpace,
  setupLine,
}: {
  namespace: string;
  tools: readonly ConnectToolChoice[];
  phone: boolean;
  offline: boolean;
  onSelectTool: (id: string) => void;
  createSpace?: ReactNode;
  setupLine?: ReactNode;
}) {
  const t = useTranslations();
  return (
    <section
      className={styles.setup}
      aria-label={t("web.agents.myAgents.setUpAgent")}
      tabIndex={-1}
    >
      <div className={styles.toolPickerSheet} data-phone={phone || undefined}>
        <div className={styles.toolPickerHead}>
          <h2 className={styles.toolPickerTitle}>
            {t("web.agents.myAgents.whichAiTitle")}
          </h2>
          <p className={styles.toolPickerLine}>
            {t.rich("web.agents.myAgents.whichAiLine", {
              namespace,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </p>
        </div>
        <div className={styles.toolGrid} data-phone={phone || undefined}>
          {tools.map((item) => {
            const isOther = item.id === "other";
            return (
              <button
                key={item.id}
                type="button"
                className={styles.toolGridButton}
                data-other={isOther || undefined}
                disabled={offline}
                onClick={() => {
                  onSelectTool(item.id);
                }}
              >
                {!isOther && (
                  <span className={styles.toolGridLogo} aria-hidden="true">
                    <HarnessLogo
                      harness={item.id}
                      namedBy={item.label}
                      presentation="nested"
                      variant="brand"
                      size="picker"
                    />
                  </span>
                )}
                <span className={styles.toolGridLabel}>{item.label}</span>
              </button>
            );
          })}
        </div>
        {createSpace && (
          <div className={styles.toolPickerFooter}>{createSpace}</div>
        )}
        {setupLine}
      </div>
    </section>
  );
}

function formatFinishedDate(
  iso: string,
  nowMs: number,
  format: ReturnType<typeof useFormats>,
  t: Translate,
): string {
  const parsed = Date.parse(iso);
  if (Number.isNaN(parsed)) return "";
  const nowDay = format.isoDay(nowMs);
  const thenDay = format.isoDay(parsed);
  const dayMs = (day: string) => {
    const [y, m, d] = day.split("-").map(Number);
    return Date.UTC(y ?? 0, (m ?? 1) - 1, d ?? 1);
  };
  const diffDays = Math.round((dayMs(nowDay) - dayMs(thenDay)) / 86_400_000);
  if (diffDays === 0) return t("web.agents.myAgents.today");
  if (diffDays === 1) return t("web.agents.myAgents.yesterday");
  if (diffDays > 1 && diffDays < 7) {
    return format.dateTime(parsed, { weekday: "long" });
  }
  return format.date(parsed, nowMs);
}

function InlineCopyAction({
  text,
  label,
  copiedLabel,
  disabled,
  onFailed,
}: {
  text: string;
  label: string;
  copiedLabel: string;
  disabled?: boolean;
  onFailed: (value: string) => void;
}) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => {
      setCopied(false);
    }, 2000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [copied]);

  return (
    <button
      type="button"
      className={styles.thenTryCopy}
      disabled={disabled}
      onClick={() => {
        void copyText(text).then(
          () => {
            setCopied(true);
          },
          () => {
            onFailed(text);
          },
        );
      }}
    >
      {copied ? copiedLabel : label}
    </button>
  );
}

export function isNewSingleAgent(record: AgentRecord): boolean {
  return (
    !record.task &&
    !record.failedTask &&
    record.status !== "Waiting on you" &&
    (record.finishedTasks?.length ?? 0) === 0
  );
}

export function SingleAgentHero({
  record,
  phone,
  offline,
  webBase,
  navigation,
  canOpenAgent,
  nowMs,
  onOpenAgent,
  onAddAgent,
  showAddAgent,
  addAgentRef,
  readFollowUpPrompt,
  agentRefusalEnd,
}: {
  record: AgentRecord;
  phone: boolean;
  offline: boolean;
  webBase: string;
  navigation: RouteNavigation;
  canOpenAgent: boolean;
  nowMs: number;
  onOpenAgent: () => void;
  onAddAgent?: () => void;
  showAddAgent: boolean;
  addAgentRef?: React.RefObject<HTMLButtonElement | null>;
  readFollowUpPrompt?: (agentId: string, taskKey: string) => Promise<string>;
  agentRefusalEnd?: ReactNode;
}) {
  const t = useTranslations();
  const format = useFormats();
  const [copyState, setCopyState] = useState<
    "idle" | "loading" | "copied" | "failed"
  >("idle");
  const [copyError, setCopyError] = useState<string>();
  const [manualText, setManualText] = useState<string>();
  const [tryManualText, setTryManualText] = useState<string>();

  useEffect(() => {
    if (copyState !== "copied") return;
    const timer = window.setTimeout(() => {
      setCopyState("idle");
    }, 2000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [copyState]);

  const isNew = isNewSingleAgent(record);
  const noSpace =
    Boolean(record.awaitingFirstSpace) || record.spaces.length === 0;
  const connectionWarning =
    record.connectionLabel &&
    (record.connection !== "live" ||
      record.connectionLabel !== t("web.agents.myAgents.connectionConnected"))
      ? record.connectionLabel
      : undefined;
  const suppressIdleLine =
    record.status === "Failed" || record.status === "Waiting on you";
  const statusDot =
    record.connection === "expired"
      ? "failed"
      : record.status === "Failed"
        ? "failed"
        : record.status === "Waiting on you"
          ? "waiting"
          : record.status === "Working" || isNew
            ? "working"
            : "idle";
  const blocked = useBlockedTaskLabel(record.blockingTask, navigation);
  const statusText = isNew
    ? noSpace
      ? t("web.agents.myAgents.statusIdleNoSpace")
      : t("web.agents.myAgents.justJoined")
    : (blocked ?? record.statusLabel ?? record.status);
  const starterQuestion = t("web.agents.myAgents.starterQuestion");
  const thenTryRows = [
    t("web.agents.myAgents.thenTryItem1"),
    t("web.agents.myAgents.thenTryItem2"),
  ];
  const taskHref = record.task?.href
    ? allowedRouteHref(webBase, navigation, record.task.href, "task")
    : undefined;
  const spaceName = record.task?.spaceName ?? record.spaces[0]?.name;
  const finished: readonly AgentFinishedTaskItem[] = record.finishedTasks ?? [];

  const handleCopyPrompt = async () => {
    if (!record.task || offline || copyState === "loading") return;
    setCopyError(undefined);
    setManualText(undefined);
    if (!readFollowUpPrompt) {
      const fallbackText = record.task.title;
      try {
        await copyText(fallbackText);
        setCopyState("copied");
      } catch {
        setManualText(fallbackText);
      }
      return;
    }
    setCopyState("loading");
    let promptText: string;
    try {
      promptText = await readFollowUpPrompt(record.id, record.task.key);
    } catch {
      setCopyState("failed");
      setCopyError(t("web.agents.myAgents.copyPromptFailed"));
      return;
    }
    try {
      await copyText(promptText);
      setCopyState("copied");
    } catch {
      setCopyState("idle");
      setManualText(promptText);
    }
  };

  const handleCopyStarter = async () => {
    if (offline) return;
    setManualText(undefined);
    try {
      await copyText(starterQuestion);
      setCopyState("copied");
    } catch {
      setManualText(starterQuestion);
    }
  };

  return (
    <div className={styles.heroWrap} data-phone={phone || undefined}>
      <article className={styles.heroCard} data-phone={phone || undefined}>
        <div className={styles.heroHead}>
          {canOpenAgent ? (
            <button
              type="button"
              className={styles.heroIdentity}
              onClick={onOpenAgent}
            >
              <span className={styles.heroMark}>
                <AgentMark
                  name={record.name}
                  bareName={record.name}
                  harness={record.harness}
                  tone={record.tone}
                  badge="corner"
                  size="lg"
                  hideName
                />
              </span>
              <span className={styles.heroNameWrap}>
                <span className={styles.heroAgentName}>{record.name}</span>
                {"\u2060"}
                <ChevronRight
                  size={18}
                  className={styles.heroChevron}
                  aria-hidden="true"
                />
              </span>
            </button>
          ) : (
            <div className={styles.heroIdentityStatic}>
              <span className={styles.heroMark}>
                <AgentMark
                  name={record.name}
                  bareName={record.name}
                  harness={record.harness}
                  tone={record.tone}
                  badge="corner"
                  size="lg"
                  hideName
                />
              </span>
              <span className={styles.heroAgentName}>{record.name}</span>
            </div>
          )}
          <span className={styles.heroStatus}>
            <i data-dot={statusDot} aria-hidden="true" />
            {connectionWarning ? (
              <span>
                {statusText}
                {" · "}
                <strong className={styles.heroWarning}>
                  {connectionWarning}
                </strong>
              </span>
            ) : (
              statusText
            )}
          </span>
        </div>

        {record.refusal && (
          <div className={styles.refusalLine}>
            <p>{record.refusal}</p>
            {agentRefusalEnd}
          </div>
        )}

        {record.task ? (
          <div className={styles.heroBody}>
            <p className={styles.heroEyebrow}>
              {t("web.agents.myAgents.doingNow")}
            </p>
            <h2 className={styles.heroTitle}>{record.task.title}</h2>
            {spaceName && <p className={styles.heroSpace}>{spaceName}</p>}
            <div className={styles.heroActions}>
              <Button
                className={styles.heroActionButton}
                size={phone ? "touch" : "lg"}
                variant="secondary"
                disabled={offline || copyState === "loading"}
                onClick={() => void handleCopyPrompt()}
              >
                {copyState === "copied"
                  ? t("web.agents.myAgents.copied")
                  : t("web.agents.myAgents.copyPrompt")}
              </Button>
              {taskHref && (
                <Button
                  className={styles.heroActionButton}
                  size={phone ? "touch" : "lg"}
                  variant="secondary"
                  render={
                    <a
                      href={taskHref}
                      onClick={(event) => {
                        followRouteLink(event, taskHref, navigation.onNavigate);
                      }}
                    />
                  }
                >
                  {t("web.agents.myAgents.openTask")}
                </Button>
              )}
            </div>
            {copyError && (
              <p className={styles.heroError} role="status">
                {copyError}
              </p>
            )}
            {manualText && (
              <ManualCopy
                value={manualText}
                label={t("web.agents.myAgents.copyPrompt")}
              />
            )}
          </div>
        ) : isNew ? (
          <div className={styles.heroBody}>
            <h2 className={styles.heroTitle}>
              {t("web.agents.myAgents.askPrompt", { prompt: starterQuestion })}
            </h2>
            {spaceName && <p className={styles.heroSpace}>{spaceName}</p>}
            <div className={styles.heroActions}>
              <Button
                className={styles.heroCopyPrimary}
                size={phone ? "touch" : "lg"}
                variant="primary"
                disabled={offline}
                onClick={() => void handleCopyStarter()}
              >
                {copyState === "copied"
                  ? t("web.agents.myAgents.copied")
                  : t("web.agents.myAgents.copy")}
              </Button>
            </div>
            {manualText && (
              <ManualCopy
                value={manualText}
                label={t("web.agents.myAgents.copy")}
              />
            )}
          </div>
        ) : !suppressIdleLine ? (
          <div className={styles.heroBody}>
            <p className={styles.heroIdleLine}>
              {noSpace
                ? t("web.agents.myAgents.statusIdleNoSpace")
                : t("web.agents.myAgents.nothingDoingNow")}
            </p>
          </div>
        ) : null}

        {record.pluginRequest && (
          <div className={styles.pluginHint}>
            <PluginHint
              request={record.pluginRequest}
              tool={record.pluginTool}
              phone={phone}
              offline={offline}
            />
          </div>
        )}
      </article>

      {isNew ? (
        <section
          className={styles.thenTrySection}
          aria-label={t("web.agents.myAgents.thenTry")}
        >
          <h3 className={styles.sectionLabel}>
            {t("web.agents.myAgents.thenTry")}
          </h3>
          <ul className={styles.thenTryList} role="list">
            {thenTryRows.map((rowText) => (
              <li key={rowText} className={styles.thenTryRow}>
                <span className={styles.thenTryText}>{rowText}</span>
                <InlineCopyAction
                  text={rowText}
                  label={t("web.agents.myAgents.copy")}
                  copiedLabel={t("web.agents.myAgents.copied")}
                  disabled={offline}
                  onFailed={setTryManualText}
                />
              </li>
            ))}
          </ul>
          {tryManualText && (
            <ManualCopy
              value={tryManualText}
              label={t("web.agents.myAgents.copy")}
            />
          )}
        </section>
      ) : (
        finished.length > 0 && (
          <section
            className={styles.finishedSection}
            aria-label={t("web.agents.myAgents.finished")}
          >
            <h3 className={styles.sectionLabel}>
              {t("web.agents.myAgents.finished")}
            </h3>
            <ul className={styles.finishedList} role="list">
              {finished.map((item) => {
                const href = item.href
                  ? allowedRouteHref(webBase, navigation, item.href, "task")
                  : undefined;
                const dateLabel = formatFinishedDate(
                  item.endedAt,
                  nowMs,
                  format,
                  t,
                );
                return (
                  <li key={item.id} className={styles.finishedItem}>
                    {href ? (
                      <Link
                        variant="place"
                        className={styles.finishedLink}
                        href={href}
                        onClick={(event) => {
                          followRouteLink(event, href, navigation.onNavigate);
                        }}
                      >
                        {item.title}
                      </Link>
                    ) : (
                      <span className={styles.finishedTitle}>{item.title}</span>
                    )}
                    {dateLabel && (
                      <span className={styles.finishedDate}>{dateLabel}</span>
                    )}
                  </li>
                );
              })}
            </ul>
          </section>
        )
      )}

      {phone && showAddAgent && onAddAgent && (
        <div className={styles.phoneAddBar}>
          <Button
            ref={addAgentRef}
            className={styles.phoneAddButton}
            size="touch"
            variant="secondary"
            disabled={offline}
            onClick={onAddAgent}
          >
            {t("web.agents.myAgents.addAgent")}
          </Button>
        </div>
      )}
    </div>
  );
}
