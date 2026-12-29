"use client";

import { useTranslations } from "#translator";
import {
  ConfirmDialog,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import { useFormats, type Formats } from "@lorebay/ui/format";
import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import {
  Fragment,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { AgentPromptCopy } from "../join-prompt/join-view";
import { AgentMark, type AgentMarkProps } from "@lorebay/ui/agent-mark";
import { FrameWebBase } from "../../../shell/app-frame";
import {
  ConfirmDialogPresence,
  type ConfirmationPresence,
} from "../../../shell/confirm-dialog-presence";
import {
  followRouteLink,
  isPlainLinkClick,
  relayedDecisionsHref,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import styles from "./disconnect-dialog.module.css";

type Work = {
  goals?: readonly string[];
  goalsCount?: number;
  working?: readonly string[];
  workingCount?: number;
  planned?: readonly string[];
  plannedCount?: number;
  requests?: number;
};

type DisconnectScope = {
  namespaceId: string;
  namespace: string;
  showRelayedLink?: boolean;
  relayedAgentId?: string;
  work?: Work;
};

type AgentScope = DisconnectScope & {
  remaining?: readonly string[];
  stopPrompt?: string;
} & (
    | { kind: "agent"; agentId: string; name: string }
    | {
        kind: "space";
        agentId: string;
        spaceId: string;
        name: string;
        space: string;
      }
    | { kind: "all"; sponsorId: string; count: number }
  );

type ToolScope = DisconnectScope & {
  kind: "sign-in" | "shared";
  signInId: string;
  tool: string;
  agents: readonly (Pick<AgentMarkProps, "name" | "harness" | "tone"> & {
    id: string;
    keepsWorking: boolean;
  })[];
};

/** A disconnect target's Core identifiers and the facts shown to the reader. */
export type DisconnectSubject = AgentScope | ToolScope;

function targetKey(subject: DisconnectSubject) {
  const namespace = encodeURIComponent(subject.namespaceId);
  switch (subject.kind) {
    case "agent":
      return `${namespace}/agent/${encodeURIComponent(subject.agentId)}`;
    case "space":
      return `${namespace}/space/${encodeURIComponent(subject.spaceId)}/${encodeURIComponent(subject.agentId)}`;
    case "all":
      return `${namespace}/all/${encodeURIComponent(subject.sponsorId)}`;
    case "sign-in":
    case "shared":
      return `${namespace}/sign-in/${encodeURIComponent(subject.signInId)}`;
  }
}

function workSummary(
  t: Translate,
  format: Formats,
  work?: Work,
): ConfirmDialogSection[] {
  const future = (count: number, labels: readonly string[]) => {
    if (!labels.length || labels.length > 4) {
      return <p className={styles.stopValue}>{format.number(count)}</p>;
    }
    const hidden = count - labels.length;
    if (labels.length === 1 && hidden <= 0) {
      return <p className={styles.stopValue}>{labels[0]}</p>;
    }
    return (
      <ul className={styles.taskList}>
        {labels.map((label) => (
          <li key={label}>{label}</li>
        ))}
        {hidden > 0 && (
          <li>
            {t("web.agentPages.disconnect.privateSpaceCount", {
              count: hidden,
            })}
          </li>
        )}
      </ul>
    );
  };
  const tasks = work?.working ?? [];
  const workingCount = work?.workingCount ?? tasks.length;
  const planned = work?.planned ?? [];
  const plannedCount = work?.plannedCount ?? planned.length;
  const goals = work?.goals ?? [];
  const goalsCount = work?.goalsCount ?? goals.length;
  const hiddenGoals = goalsCount - goals.length;
  const requests = work?.requests ?? 0;
  const groups = [
    ...(workingCount
      ? [
          {
            key: "working",
            label: t("web.agentPages.disconnect.workingTasksCanceled", {
              count: workingCount,
            }),
            detail: future(workingCount, tasks),
          },
        ]
      : []),
    ...(plannedCount
      ? [
          {
            key: "planned",
            label: t("web.agentPages.disconnect.plannedTasksReturned", {
              count: plannedCount,
            }),
            detail: future(plannedCount, planned),
          },
        ]
      : []),
    ...(requests
      ? [
          {
            key: "requests",
            label: t("web.agentPages.disconnect.requestsWithdrawn", {
              count: requests,
            }),
            detail: (
              <p className={styles.stopValue}>
                {t("web.agentPages.disconnect.requestCount", {
                  count: requests,
                })}
              </p>
            ),
          },
        ]
      : []),
  ];
  if (!goalsCount && !groups.length) return [];
  return [
    {
      heading: t("web.agentPages.disconnect.whatStops"),
      content: (
        <>
          {goals.map((goal, index) => (
            <p key={`${String(index)}:${goal}`}>
              {t.rich("web.agentPages.disconnect.goalLosesAgent", {
                goal,
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </p>
          ))}
          {hiddenGoals > 0 && (
            <p>
              {t("web.agentPages.disconnect.privateGoalLosesAgent", {
                count: hiddenGoals,
              })}
            </p>
          )}
          {groups.map((group) => (
            <div key={group.key} className={styles.stopGroup}>
              <p className={styles.stopLabel}>{group.label}</p>
              {group.detail}
            </div>
          ))}
        </>
      ),
    },
  ];
}

/** What `onConfirm` throws when the tool must stay: the dialog then shows why and offers no way to disconnect it. */
export class DisconnectBlocked extends Error {}

/** The target and callbacks for a disconnect confirmation. */
export type DisconnectSelection = {
  subject: DisconnectSubject;
  onClose: () => void;
  onConfirm: () => void | Promise<void>;
};

export function DisconnectDialog({
  selection,
  phone,
  offline,
  navigation,
}: {
  selection?: DisconnectSelection;
  phone: boolean;
  offline: boolean;
  navigation?: RouteNavigation;
}) {
  return (
    <ConfirmDialogPresence
      selection={selection}
      presentation={phone ? "sheet" : "dialog"}
    >
      {(current, presence) => (
        <DisconnectConfirmation
          key={targetKey(current.subject)}
          selection={current}
          {...presence}
          phone={phone}
          offline={offline}
          navigation={navigation}
        />
      )}
    </ConfirmDialogPresence>
  );
}

function DisconnectConfirmation({
  selection,
  phone,
  offline,
  navigation,
  ...presence
}: ConfirmationPresence & {
  selection: DisconnectSelection;
  phone: boolean;
  offline: boolean;
  navigation?: RouteNavigation;
}) {
  const t = useTranslations();
  const format = useFormats();
  const base = useContext(FrameWebBase);
  const { subject, onClose, onConfirm } = selection;
  const open = presence.open;
  const [dialog, setDialog] = useState<{
    open: boolean;
    phase: "ready" | "saving" | "refused";
    error?: string;
    blocked?: boolean;
  }>({ open, phase: "ready" });
  if (dialog.open !== open) setDialog({ open, phase: "ready" });

  const active = useRef<{ accepted: boolean }>(undefined);
  const refusal = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    active.current = open ? { accepted: false } : undefined;
    return () => {
      active.current = undefined;
    };
  }, [open]);
  useEffect(() => {
    if (dialog.phase === "refused") {
      refusal.current?.scrollIntoView({ block: "nearest" });
    }
  }, [dialog.phase]);

  async function accept() {
    const intent = active.current;
    if (!intent || offline || intent.accepted) return;
    intent.accepted = true;
    setDialog({ open, phase: "saving" });
    try {
      await onConfirm();
    } catch (error) {
      if (active.current === intent) {
        intent.accepted = false;
        const errorMessage =
          error instanceof Error && error.message.trim()
            ? error.message.trim()
            : undefined;
        setDialog({
          open,
          phase: "refused",
          error: errorMessage,
          blocked: error instanceof DisconnectBlocked,
        });
      }
      return;
    }
    if (active.current === intent) onClose();
  }
  const endsTool = "tool" in subject;
  const isAll = !endsTool && subject.kind === "all";
  const name = endsTool || subject.kind === "all" ? "" : subject.name;
  const isolatedName = `\u2068${name}\u2069`;
  const room = endsTool
    ? ""
    : subject.kind === "space"
      ? subject.space
      : subject.namespace;
  const isolatedRoom = `\u2068${room}\u2069`;
  const title = endsTool
    ? t("web.agentPages.disconnect.titleTool", {
        tool: `\u2068${subject.tool}\u2069`,
      })
    : subject.kind === "space"
      ? t("web.agentPages.disconnect.titleSpace", {
          name: isolatedName,
          room: isolatedRoom,
        })
      : isAll
        ? t("web.agentPages.disconnect.titleAll", { room: isolatedRoom })
        : t("web.agentPages.disconnect.titleAgent", {
            name: isolatedName,
            room: isolatedRoom,
          });
  const confirm = endsTool
    ? t("web.agentPages.disconnect.confirmTool")
    : subject.kind === "space"
      ? t("web.agentPages.disconnect.confirmSpace", { name: isolatedName })
      : isAll
        ? t("web.agentPages.disconnect.confirmAll")
        : t("web.agentPages.disconnect.confirmAgent", { name: isolatedName });
  const relayedHref =
    subject.showRelayedLink && navigation
      ? relayedDecisionsHref(base, navigation, subject.relayedAgentId)
      : undefined;
  const relayedAgentName =
    subject.kind === "agent" || subject.kind === "space"
      ? subject.name
      : subject.kind === "sign-in" && subject.agents.length === 1
        ? subject.agents[0]?.name
        : undefined;
  const relayedLink = relayedHref ? (
    <p>
      <Link
        href={relayedHref}
        onClick={(event) => {
          if (isPlainLinkClick(event)) onClose();
          followRouteLink(event, relayedHref, navigation?.onNavigate);
        }}
      >
        {relayedAgentName
          ? t.rich("web.agentPages.disconnect.seeRecordedByAgent", {
              name: relayedAgentName,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })
          : t("web.agentPages.disconnect.seeRecordedByAgents")}
      </Link>
    </p>
  ) : null;

  return (
    <ConfirmDialog
      {...presence}
      className={endsTool ? styles.effects : undefined}
      variant="counted-effects"
      confirmDisabled={offline || dialog.blocked}
      confirmLoading={dialog.phase === "saving" || undefined}
      confirmLoadingLabel={
        subject.kind === "space"
          ? t("web.agentPages.disconnect.removing")
          : t("web.agentPages.disconnect.disconnecting")
      }
      presentation={phone ? "sheet" : "dialog"}
      title={title}
      cancelLabel={
        endsTool
          ? t("web.agentPages.disconnect.keepIt")
          : isAll
            ? t("web.agentPages.disconnect.keepAll")
            : t("web.agentPages.disconnect.keepName", { name: isolatedName })
      }
      confirmLabel={confirm}
      tone="danger"
      onOpenChange={(open, details) => {
        if (open) return;
        if (dialog.phase === "saving") {
          details.cancel();
          return;
        }
        if (details.returnValue === "confirm") {
          details.cancel();
          void accept();
        } else onClose();
      }}
      sections={
        endsTool
          ? [
              {
                heading: t("web.agentPages.disconnect.access"),
                rows: [
                  [
                    subject.tool,
                    <Fragment key="ends">
                      {t.rich("web.agentPages.disconnect.signInEnds", {
                        nowrap: (chunks) => (
                          <span className={styles.nowrap}>{chunks}</span>
                        ),
                      })}
                    </Fragment>,
                  ],
                ],
              },
              {
                heading: t("web.agentPages.disconnect.agentsAffected"),
                rows: subject.agents.map((agent) => {
                  const value = dialog.blocked ? (
                    <Fragment key="no-other">
                      {t.rich("web.agentPages.disconnect.noOtherSignIn", {
                        nowrap: (chunks) => (
                          <span className={styles.nowrap}>{chunks}</span>
                        ),
                      })}
                    </Fragment>
                  ) : agent.keepsWorking ? (
                    <Fragment key="keeps-working">
                      {t.rich(
                        "web.agentPages.disconnect.keepsWorkingOtherSignIn",
                        {
                          nowrap: (chunks) => (
                            <span className={styles.nowrap}>{chunks}</span>
                          ),
                        },
                      )}
                    </Fragment>
                  ) : (
                    t.rich("web.agentPages.disconnect.signInAgain", {
                      tool: subject.tool,
                      namespace: subject.namespace,
                      v: (chunks) => <bdi>{chunks}</bdi>,
                    })
                  );
                  return agent.harness || agent.tone
                    ? ([
                        <AgentMark
                          key={agent.id}
                          name={agent.name}
                          harness={agent.harness}
                          tone={agent.tone}
                          nested
                        />,
                        value,
                        agent.id,
                      ] as const)
                    : ([agent.name, value, agent.id] as const);
                }),
              },
              ...workSummary(t, format, subject.work),
              ...(relayedLink
                ? [
                    {
                      heading: t("web.agentPages.disconnect.whatStays"),
                      content: relayedLink,
                    },
                  ]
                : []),
            ]
          : [
              {
                heading: t("web.agentPages.disconnect.access"),
                content: (
                  <>
                    <p>
                      {subject.kind !== "all"
                        ? t.rich("web.agentPages.disconnect.losesAccess", {
                            name,
                            room,
                            v: (chunks) => <bdi>{chunks}</bdi>,
                          })
                        : t.rich("web.agentPages.disconnect.agentsLoseAccess", {
                            count: subject.count,
                            room,
                            v: (chunks) => <bdi>{chunks}</bdi>,
                          })}
                    </p>
                    <p>
                      {subject.kind !== "all"
                        ? t.rich("web.agentPages.disconnect.cantStopRuntime", {
                            brand: t("brand"),
                            name,
                            v: (chunks) => <bdi>{chunks}</bdi>,
                          })
                        : t("web.agentPages.disconnect.cantStopAllRuntimes", {
                            brand: t("brand"),
                          })}
                    </p>
                    {subject.stopPrompt && (
                      <AgentPromptCopy
                        label={t("web.agentPages.disconnect.copyStopPrompt")}
                        text={subject.stopPrompt}
                        size={phone ? "touch" : "md"}
                        variant="secondary"
                        disabled={offline}
                      />
                    )}
                  </>
                ),
              },
              ...workSummary(t, format, subject.work),
              {
                heading: t("web.agentPages.disconnect.whatStays"),
                content: (
                  <>
                    <p>
                      {subject.kind !== "all"
                        ? t.rich("web.agentPages.disconnect.recordsKeep", {
                            name,
                            v: (chunks) => <bdi>{chunks}</bdi>,
                          })
                        : t("web.agentPages.disconnect.allRecordsKeep")}
                    </p>
                    {subject.remaining?.map((item) => (
                      <p key={item}>{item}</p>
                    ))}
                    <p>
                      {isAll
                        ? t("web.agentPages.disconnect.bringBackAll")
                        : subject.kind === "space"
                          ? t("web.agentPages.disconnect.bringBackToSpace")
                          : t.rich("web.agentPages.disconnect.bringBack", {
                              name,
                              v: (chunks) => <bdi>{chunks}</bdi>,
                            })}
                    </p>
                    {relayedLink}
                  </>
                ),
              },
            ]
      }
    >
      {dialog.phase === "refused" && (
        <Notice
          ref={refusal}
          role="alert"
          tone={dialog.blocked ? "warning" : "danger"}
          variant="tinted"
        >
          {dialog.error ?? t("web.agentPages.disconnect.failed")}
        </Notice>
      )}
    </ConfirmDialog>
  );
}
