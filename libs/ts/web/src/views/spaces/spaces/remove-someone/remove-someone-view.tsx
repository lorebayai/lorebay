"use client";

import { personFirstName } from "@lorebay/ui/person-initials";
import { useTranslations } from "#translator";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";

import { Button } from "@lorebay/ui/button";
import {
  ConfirmDialog,
  type ConfirmDialogRow,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import { Notice } from "@lorebay/ui/notice";
import { usePhonePreference } from "@lorebay/ui/popover";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Agent, Modal } from "@lorebay/ui/space-list";
import { useState, type ReactNode } from "react";
import type {
  MemberChange,
  RosterAgent,
  RosterPerson,
} from "../members/members-model";
import css from "./remove-someone-view.module.css";

type Effect = {
  label: string;
  outcome?: string;
  records?: readonly { id: string; title: string }[];
};
export interface MemberHandoff {
  id: string;
  label: string;
  count?: number;
  defaultId?: string;
  defaultName?: string;
  note?: string;
  records?: readonly { id: string; title: string }[];
  recipients?: readonly { id: string; name: string }[];
}
export interface RemovalData {
  agents: readonly {
    agent: RosterAgent;
    effects: readonly Effect[];
    tasksCanceled?: number;
    plannedTasksReturned?: number;
    requestsWithdrawn?: number;
    goalsReleased?: number;
  }[];
  goals: readonly MemberHandoff[];
  requests?: MemberHandoff;
  requestGroups?: readonly MemberHandoff[];
  requestOverride?: MemberHandoff;
  serverLines?: readonly string[];
  refusal?: string;
}
export interface RemoveSomeoneViewProps {
  presence: ConfirmationPresence;
  space: string;
  phone: boolean;
  change: MemberChange;
  person: RosterPerson;
  data: RemovalData;
  confirmPending?: boolean;
  confirmError?: string;
  previewPending?: boolean;
  previewError?: string;
  previewReset?: {
    id: number;
    recipients: Readonly<Record<string, string>>;
  };
  onClose: () => void;
  onConfirm: (recipients: Readonly<Record<string, string>>) => void;
  onRefreshPreview?: (recipients: Readonly<Record<string, string>>) => void;
  onRetryPreview?: () => void;
  onRestorePreview?: () => void;
}

export function RemoveSomeoneView({
  presence,
  space,
  phone,
  change,
  person,
  data,
  confirmPending,
  confirmError,
  previewPending,
  previewError,
  previewReset,
  onClose,
  onConfirm,
  onRefreshPreview,
  onRetryPreview,
  onRestorePreview,
}: RemoveSomeoneViewProps) {
  const t = useTranslations();
  const questionPhone = usePhonePreference() === true;
  const {
    agents,
    goals,
    requests,
    requestGroups,
    requestOverride,
    serverLines,
    refusal,
  } = data;
  // Only an agent's own role change lists the subject among its agents.
  const agent = agents.find((entry) => entry.agent.id === person.id)?.agent;
  const listed = agent
    ? agents.filter(({ effects }) => effects.length > 0)
    : agents;
  const first = agent ? person.name : personFirstName(person.name);
  const leaving = change.kind === "leave";
  const demoting = change.kind === "viewer";
  const requestList = requestGroups?.length
    ? requestGroups
    : requests
      ? [requests]
      : [];
  const selectable = [
    ...goals,
    ...requestList.filter((item) => item.recipients?.length),
    ...(requestOverride ? [requestOverride] : []),
  ];
  const [chosen, setChosen] = useState<Readonly<Record<string, string>>>({});
  const [appliedReset, setAppliedReset] = useState<number>();
  if (previewReset && previewReset.id !== appliedReset) {
    setAppliedReset(previewReset.id);
    setChosen(previewReset.recipients);
  }
  const recipients = Object.fromEntries(
    selectable.map(({ id, defaultId, recipients }) => {
      const hasOverride = Object.hasOwn(chosen, id);
      const current = chosen[id];
      if (id === "requests" && hasOverride && current === "") {
        return [id, ""];
      }
      return [
        id,
        current && recipients?.some(({ id }) => id === current)
          ? current
          : (defaultId ?? ""),
      ];
    }),
  );
  const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
  const titlePlain = leaving
    ? t("web.spaceManage.removeSomeone.leaveTitlePlain", {
        space: `\u2068${space}\u2069`,
      })
    : demoting
      ? t("web.spaceManage.removeSomeone.viewerTitlePlain", {
          person: `\u2068${person.name}\u2069`,
        })
      : t("web.spaceManage.removeSomeone.removeTitlePlain", {
          person: `\u2068${person.name}\u2069`,
        });
  const title = leaving
    ? t.rich("web.spaceManage.removeSomeone.leaveTitle", { space, bdi })
    : demoting
      ? t.rich("web.spaceManage.removeSomeone.viewerTitle", {
          person: person.name,
          bdi,
        })
      : t.rich("web.spaceManage.removeSomeone.removeTitle", {
          person: person.name,
          bdi,
        });
  const actionPlain = leaving
    ? t("web.spaceManage.removeSomeone.leaveActionPlain")
    : demoting
      ? t("web.spaceManage.removeSomeone.viewerActionPlain")
      : t("web.spaceManage.removeSomeone.removeActionPlain");
  const action = leaving
    ? t("web.spaceManage.removeSomeone.leaveAction")
    : demoting
      ? t("web.spaceManage.removeSomeone.viewerAction")
      : t("web.spaceManage.removeSomeone.removeAction");
  const cancel = leaving
    ? t("web.spaceManage.removeSomeone.leaveCancel")
    : demoting
      ? t("web.spaceManage.removeSomeone.viewerCancel")
      : t("web.spaceManage.removeSomeone.removeCancel");

  if (refusal) {
    return (
      <Modal
        title={titlePlain}
        phone={phone}
        onClose={onClose}
        action={
          <Button size={phone ? "touch" : "lg"} onClick={onClose}>
            {t("web.spaceManage.removeSomeone.backToMembers")}
          </Button>
        }
      >
        <Notice tone="warning">{refusal}</Notice>
      </Modal>
    );
  }

  function pickRecipient(handoffId: string, value: string) {
    if (confirmPending) return;
    const next = { ...chosen, [handoffId]: value };
    setChosen(next);
    if (leaving && onRefreshPreview) {
      onRefreshPreview({ ...recipients, [handoffId]: value });
    }
  }

  function selectedRecipient(handoff: MemberHandoff) {
    const selectedId = recipients[handoff.id];
    const match = handoff.recipients?.find(({ id }) => id === selectedId);
    if (match) return match;
    if (handoff.defaultId && handoff.defaultName) {
      return { id: handoff.defaultId, name: handoff.defaultName };
    }
    return undefined;
  }

  function recipientControl(handoff: MemberHandoff) {
    if (handoff.recipients?.length) {
      const selected = handoff.recipients.find(
        ({ id }) => id === recipients[handoff.id],
      );
      return (
        <Select
          presentation={questionPhone ? "sheet" : "auto"}
          disabled={confirmPending}
          value={recipients[handoff.id]}
          onValueChange={(value) => {
            if (confirmPending || typeof value !== "string") return;
            if (
              (handoff.id === "requests" && value === "") ||
              handoff.recipients?.some(({ id }) => id === value)
            ) {
              pickRecipient(handoff.id, value);
            }
          }}
        >
          <SelectTrigger
            className={css.recipientTrigger}
            disabled={confirmPending}
            aria-label={t("web.spaceManage.removeSomeone.passToLabel", {
              label: `\u2068${handoff.label}\u2069`,
            })}
          >
            <SelectValue>
              {selected?.name ??
                t("web.spaceManage.removeSomeone.requestOverrideCurrent")}
            </SelectValue>
          </SelectTrigger>
          <SelectContent
            sheetTitle={
              questionPhone
                ? t("web.spaceManage.removeSomeone.passLabelTo", {
                    label: `\u2068${handoff.label}\u2069`,
                  })
                : undefined
            }
          >
            <SelectList>
              {handoff.id === "requests" && (
                <SelectItem value="" key="__default__">
                  {t("web.spaceManage.removeSomeone.requestOverrideCurrent")}
                </SelectItem>
              )}
              {handoff.recipients.map(({ id, name }) => (
                <SelectItem value={id} key={id}>
                  {name}
                </SelectItem>
              ))}
            </SelectList>
          </SelectContent>
        </Select>
      );
    }
    const chosenPerson = selectedRecipient(handoff);
    return (
      <span>
        {chosenPerson
          ? t.rich("web.spaceManage.removeSomeone.passTo", {
              name: chosenPerson.name,
              bdi,
            })
          : t("web.spaceManage.removeSomeone.passToPeople")}
      </span>
    );
  }

  const tasksCanceled = agents.reduce(
    (sum, entry) => sum + (entry.tasksCanceled ?? 0),
    0,
  );
  const requestsWithdrawn = agents.reduce(
    (sum, entry) => sum + (entry.requestsWithdrawn ?? 0),
    0,
  );

  const requestCount = requestList.reduce(
    (sum, group) => sum + (group.count ?? group.records?.length ?? 1),
    0,
  );
  const handoffTotal = goals.length + requestCount;
  const recipientNames = new Map<string, string>();
  let hasFallbackRecipient = false;
  for (const handoff of [...goals, ...requestList]) {
    const target = selectedRecipient(handoff);
    if (target) {
      recipientNames.set(target.id, target.name);
    } else {
      hasFallbackRecipient = true;
    }
  }
  const recipientValues = [...recipientNames.values()].map(
    (name) => `\u2068${name}\u2069`,
  );
  const firstRecipient = recipientValues[0];
  const handoffTargetText = !firstRecipient
    ? t("web.spaceManage.removeSomeone.goToFallback")
    : recipientValues.length === 1 && !hasFallbackRecipient
      ? t("web.spaceManage.removeSomeone.goToOne", {
          total: handoffTotal,
          name: firstRecipient,
        })
      : recipientValues.length === 1
        ? t("web.spaceManage.removeSomeone.goToOthers", {
            total: handoffTotal,
            name: firstRecipient,
          })
        : t("web.spaceManage.removeSomeone.goToPeople", {
            total: handoffTotal,
            count: recipientValues.length + (hasFallbackRecipient ? 1 : 0),
          });

  const singleAffected = !agent && listed.length === 1 ? listed[0] : undefined;
  const agentOutcome = demoting
    ? t("web.spaceManage.removeSomeone.readsOnly")
    : t("web.spaceManage.removeSomeone.leavesSpace", {
        count: Math.max(1, listed.length),
      });
  const agentRow: ConfirmDialogRow | undefined = singleAffected
    ? [
        <span className={css.agentFact} key={singleAffected.agent.id}>
          <Agent {...singleAffected.agent} label />
        </span>,
        agentOutcome,
        `agent:${singleAffected.agent.id}`,
      ]
    : !agent && listed.length > 1
      ? [
          t("web.spaceManage.removeSomeone.agentCount", {
            count: listed.length,
          }),
          agentOutcome,
          "agents",
        ]
      : undefined;

  const canceledRow: ConfirmDialogRow | undefined =
    tasksCanceled > 0
      ? [
          t("web.spaceManage.removeSomeone.canceledTasksRow", {
            count: tasksCanceled,
          }),
          t("web.spaceManage.removeSomeone.canceled"),
          "canceled-tasks",
        ]
      : undefined;

  const withdrawnRow: ConfirmDialogRow | undefined =
    requestsWithdrawn > 0
      ? [
          t("web.spaceManage.removeSomeone.withdrawnRequestsRow", {
            count: requestsWithdrawn,
          }),
          t("web.spaceManage.removeSomeone.withdrawn"),
          "withdrawn-requests",
        ]
      : undefined;

  const handoffRow: ConfirmDialogRow | undefined =
    handoffTotal > 0
      ? [
          t("web.spaceManage.removeSomeone.handoffCounts", {
            goals: goals.length,
            requests: requestCount,
          }),
          handoffTargetText,
          "handoffs",
        ]
      : undefined;

  const desktopFacts = [
    ...(demoting && agentRow ? [agentRow] : []),
    ...(canceledRow ? [canceledRow] : []),
    ...(withdrawnRow ? [withdrawnRow] : []),
    ...(handoffRow ? [handoffRow] : []),
  ].slice(0, 3);
  const facts = questionPhone ? [] : desktopFacts;

  const hasServerLines = Boolean(serverLines && serverLines.length > 0);
  const summaryParts: ReactNode[] = [];
  if (questionPhone) {
    if (!hasServerLines) {
      if (leaving) {
        summaryParts.push(
          !agent && singleAffected
            ? t.rich(
                "web.spaceManage.removeSomeone.leaveAccessWithAgentPhone",
                {
                  agent: singleAffected.agent.name,
                  bdi,
                },
              )
            : !agent && listed.length > 1
              ? t("web.spaceManage.removeSomeone.leaveAccessWithAgentsPhone", {
                  count: listed.length,
                })
              : t("web.spaceManage.removeSomeone.leaveAccessPhone"),
        );
      } else if (demoting) {
        summaryParts.push(
          !agent && singleAffected
            ? t.rich(
                "web.spaceManage.removeSomeone.viewerAccessWithAgentPhone",
                {
                  person: first,
                  agent: singleAffected.agent.name,
                  bdi,
                },
              )
            : !agent && listed.length > 1
              ? t.rich(
                  "web.spaceManage.removeSomeone.viewerAccessWithAgentsPhone",
                  {
                    person: first,
                    count: listed.length,
                    bdi,
                  },
                )
              : t.rich("web.spaceManage.removeSomeone.viewerAccessPhone", {
                  person: first,
                  bdi,
                }),
        );
      } else {
        summaryParts.push(
          !agent && singleAffected
            ? t.rich(
                "web.spaceManage.removeSomeone.removeAccessWithAgentPhone",
                {
                  person: first,
                  agent: singleAffected.agent.name,
                  bdi,
                },
              )
            : !agent && listed.length > 1
              ? t.rich(
                  "web.spaceManage.removeSomeone.removeAccessWithAgentsPhone",
                  {
                    person: first,
                    count: listed.length,
                    bdi,
                  },
                )
              : t.rich("web.spaceManage.removeSomeone.removeAccessPhone", {
                  person: first,
                  bdi,
                }),
        );
      }
    }
    const target = !firstRecipient
      ? t("web.spaceManage.removeSomeone.phoneTargetDeciders")
      : recipientValues.length === 1 && !hasFallbackRecipient
        ? firstRecipient
        : recipientValues.length === 1
          ? t("web.spaceManage.removeSomeone.phoneTargetDeciders")
          : t("web.spaceManage.removeSomeone.phoneTargetPeople", {
              count: recipientValues.length + (hasFallbackRecipient ? 1 : 0),
            });
    const hasHandoff = handoffTotal > 0;
    if (tasksCanceled > 0 && requestsWithdrawn > 0 && hasHandoff) {
      summaryParts.push(
        t("web.spaceManage.removeSomeone.phoneOutcomeBothAndHandoff", {
          tasks: tasksCanceled,
          requests: requestsWithdrawn,
          target,
        }),
      );
    } else if (tasksCanceled > 0 && requestsWithdrawn > 0) {
      summaryParts.push(
        t("web.spaceManage.removeSomeone.phoneOutcomeBoth", {
          tasks: tasksCanceled,
          requests: requestsWithdrawn,
        }),
      );
    } else if (tasksCanceled > 0 && hasHandoff) {
      summaryParts.push(
        t("web.spaceManage.removeSomeone.phoneOutcomeTasksAndHandoff", {
          count: tasksCanceled,
          target,
        }),
      );
    } else if (requestsWithdrawn > 0 && hasHandoff) {
      summaryParts.push(
        t("web.spaceManage.removeSomeone.phoneOutcomeRequestsAndHandoff", {
          count: requestsWithdrawn,
          target,
        }),
      );
    } else if (tasksCanceled > 0) {
      summaryParts.push(
        t("web.spaceManage.removeSomeone.phoneOutcomeTasks", {
          count: tasksCanceled,
        }),
      );
    } else if (requestsWithdrawn > 0) {
      summaryParts.push(
        t("web.spaceManage.removeSomeone.phoneOutcomeRequests", {
          count: requestsWithdrawn,
        }),
      );
    } else if (hasHandoff) {
      summaryParts.push(
        t("web.spaceManage.removeSomeone.phoneOutcomeHandoff", {
          goals: goals.length,
          requests: requestCount,
          target,
        }),
      );
    }
  } else if (!hasServerLines) {
    if (leaving) {
      summaryParts.push(
        !agent && singleAffected
          ? t.rich("web.spaceManage.removeSomeone.leaveAccessWithAgent", {
              agent: singleAffected.agent.name,
              space,
              bdi,
            })
          : !agent && listed.length > 1
            ? t.rich("web.spaceManage.removeSomeone.leaveAccessWithAgents", {
                count: listed.length,
                space,
                bdi,
              })
            : t("web.spaceManage.removeSomeone.leaveAccess"),
      );
    } else if (demoting) {
      summaryParts.push(
        t.rich("web.spaceManage.removeSomeone.viewerAccess", {
          person: first,
          space,
          bdi,
        }),
      );
    } else {
      summaryParts.push(
        !agent && singleAffected
          ? t.rich("web.spaceManage.removeSomeone.removeAccessWithAgent", {
              person: first,
              agent: singleAffected.agent.name,
              space,
              bdi,
            })
          : !agent && listed.length > 1
            ? t.rich("web.spaceManage.removeSomeone.removeAccessWithAgents", {
                person: first,
                count: listed.length,
                space,
                bdi,
              })
            : t.rich("web.spaceManage.removeSomeone.removeAccess", {
                person: first,
                space,
                bdi,
              }),
      );
    }
  }

  const description =
    summaryParts.length > 0 ? (
      <>
        {summaryParts.map((part, index) => (
          <span key={index}>
            {index > 0 ? " " : null}
            {part}
          </span>
        ))}
      </>
    ) : undefined;

  const details: ConfirmDialogSection[] = [];
  if (questionPhone && desktopFacts.length > 0) {
    details.push({ id: "summary", heading: "", rows: desktopFacts });
  }
  for (const { agent: affected, effects } of listed) {
    const rows: ConfirmDialogRow[] = [];
    if (!agent && !demoting) {
      rows.push([
        affected.name,
        t("web.spaceManage.removeSomeone.leavesSpace", { count: 1 }),
        `disc:${affected.id}`,
      ]);
      rows.push([
        t("web.spaceManage.removeSomeone.otherSpacesStay"),
        "",
        `other:${affected.id}`,
      ]);
    }
    for (const [index, effect] of effects.entries()) {
      rows.push([
        effect.label,
        effect.outcome ?? "",
        `eff:${affected.id}:${String(index)}`,
      ]);
      for (const record of effect.records ?? []) {
        rows.push([
          record.title,
          effect.outcome ?? "",
          `rec:${affected.id}:${record.id}`,
        ]);
      }
    }
    if (rows.length > 0) {
      details.push({
        id: `agent:${affected.id}`,
        heading: agent
          ? t("web.spaceManage.removeSomeone.effects")
          : affected.name,
        rows,
      });
    }
  }
  if (goals.length > 0) {
    details.push({
      id: "goals",
      heading: t("web.spaceManage.removeSomeone.goalsPassingOnCount", {
        count: goals.length,
      }),
      rows: goals.map((goal) => [
        goal.label,
        recipientControl(goal),
        `goal:${goal.id}`,
      ]),
    });
  }
  if (requestList.length > 0 || requestOverride) {
    const reqRows: ConfirmDialogRow[] = [];
    for (const handoff of requestList) {
      reqRows.push([
        handoff.label,
        recipientControl(handoff),
        `req:${handoff.id}`,
      ]);
      for (const record of handoff.records ?? []) {
        reqRows.push([
          record.title,
          selectedRecipient(handoff)?.name ??
            t("web.spaceManage.removeSomeone.passToPeople"),
          `req-rec:${handoff.id}:${record.id}`,
        ]);
      }
      if (handoff.note) {
        reqRows.push([handoff.note, "", `req-note:${handoff.id}`]);
      }
    }
    if (requestOverride) {
      reqRows.push([
        t("web.spaceManage.removeSomeone.requestOverrideLabel"),
        recipientControl(requestOverride),
        "req-override",
      ]);
      if (requestOverride.note) {
        reqRows.push([requestOverride.note, "", "req-override-note"]);
      }
    }
    details.push({
      id: "requests",
      heading: t("web.spaceManage.removeSomeone.openRequestsPassingOn"),
      rows: reqRows,
    });
  }

  const consequences =
    hasServerLines && serverLines ? (
      <div className={css.serverLines}>
        {serverLines.map((line, index) => (
          <p key={`${String(index)}:${line}`}>{line}</p>
        ))}
        {!agent && listed.length > 0 && !demoting && (
          <p>
            {singleAffected
              ? t.rich("web.spaceManage.removeSomeone.agentLosesAccessToo", {
                  agent: singleAffected.agent.name,
                  bdi,
                })
              : t("web.spaceManage.removeSomeone.agentsLoseAccessToo", {
                  count: listed.length,
                })}
          </p>
        )}
        {!agent && listed.length > 0 && demoting && questionPhone && (
          <p>
            {t.rich("web.spaceManage.removeSomeone.phoneAgentReadsOnly", {
              count: listed.length,
              agent: singleAffected?.agent.name ?? "",
              bdi,
            })}
          </p>
        )}
      </div>
    ) : undefined;

  const previewBlocked = Boolean(leaving && (previewPending || previewError));
  const previewNotice =
    leaving && previewPending ? (
      <Notice role="status" tone="info">
        {t("web.spaceManage.removeSomeone.previewChecking")}
      </Notice>
    ) : leaving && previewError ? (
      <Notice role="alert" tone="warning" variant="tinted">
        <span>{previewError}</span>{" "}
        {onRetryPreview && (
          <Button
            size="sm"
            variant="ghost"
            type="button"
            onClick={onRetryPreview}
          >
            {t("web.spaceManage.removeSomeone.previewRetry")}
          </Button>
        )}
        {onRestorePreview && (
          <Button
            size="sm"
            variant="ghost"
            type="button"
            onClick={onRestorePreview}
          >
            {t("web.spaceManage.removeSomeone.previewKeepPrevious")}
          </Button>
        )}
      </Notice>
    ) : undefined;
  const errorNotice =
    confirmError && !confirmPending ? (
      <Notice role="alert" tone="danger" variant="tinted">
        {confirmError}
      </Notice>
    ) : undefined;

  return (
    <ConfirmDialog
      {...presence}
      title={title}
      description={description}
      facts={facts}
      details={details}
      consequences={consequences}
      notice={
        errorNotice || previewNotice ? (
          <>
            {previewNotice}
            {errorNotice}
          </>
        ) : undefined
      }
      presentation={questionPhone ? "sheet" : "dialog"}
      confirmLabel={action}
      cancelLabel={cancel}
      tone={demoting ? "default" : "danger"}
      dismissible={!confirmPending}
      confirmDisabled={confirmPending || previewBlocked}
      confirmLoading={confirmPending || undefined}
      confirmLoadingLabel={actionPlain}
      onOpenChange={(open, details) => {
        if (open || confirmPending) return;
        if (details.returnValue !== "confirm") {
          onClose();
          return;
        }
        details.cancel();
        if (previewBlocked) return;
        onConfirm(recipients);
      }}
    />
  );
}
