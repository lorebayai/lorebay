"use client";

import { useTranslations } from "#translator";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";

import { Button } from "@lorebay/ui/button";
import {
  ConfirmDialog,
  type ConfirmDialogRow,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import { Notice } from "@lorebay/ui/notice";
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
  previewUnavailable?: boolean;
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
  onClose: () => void;
  onConfirm: (recipients: Readonly<Record<string, string>>) => void;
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
  onClose,
  onConfirm,
}: RemoveSomeoneViewProps) {
  const t = useTranslations();
  const { agents, goals, requests, requestGroups, previewUnavailable, refusal } =
    data;
  // Only an agent's own role change lists the subject among its agents.
  const agent = agents.find((entry) => entry.agent.id === person.id)?.agent;
  const listed = agent
    ? agents.filter(({ effects }) => effects.length > 0)
    : agents;
  const first = agent
    ? person.name
    : (person.name.split(" ")[0] ?? person.name);
  const leaving = change.kind === "leave";
  const demoting = change.kind === "viewer";
  const requestList = requestGroups?.length
    ? requestGroups
    : requests
      ? [requests]
      : [];
  const options = [...goals, ...requestList];
  const [chosen, setChosen] = useState<Readonly<Record<string, string>>>({});
  const recipients = Object.fromEntries(
    options.map(({ id, defaultId, recipients }) => {
      const current = chosen[id];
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
          presentation={phone ? "sheet" : "auto"}
          value={recipients[handoff.id]}
          onValueChange={(value) => {
            if (
              typeof value === "string" &&
              handoff.recipients?.some(({ id }) => id === value)
            ) {
              setChosen((entries) => ({ ...entries, [handoff.id]: value }));
            }
          }}
        >
          <SelectTrigger
            className={css.recipientTrigger}
            aria-label={t("web.spaceManage.removeSomeone.passToLabel", {
              label: `\u2068${handoff.label}\u2069`,
            })}
          >
            <SelectValue>{selected?.name}</SelectValue>
          </SelectTrigger>
          <SelectContent
            sheetTitle={
              phone
                ? t("web.spaceManage.removeSomeone.passLabelTo", {
                    label: `\u2068${handoff.label}\u2069`,
                  })
                : undefined
            }
          >
            <SelectList>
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
  const goalsReleased = agents.reduce(
    (sum, entry) => sum + (entry.goalsReleased ?? 0),
    0,
  );
  const plannedTasksReturned = agents.reduce(
    (sum, entry) => sum + (entry.plannedTasksReturned ?? 0),
    0,
  );

  const requestCount = requestList.reduce(
    (sum, group) => sum + (group.count ?? group.records?.length ?? 1),
    0,
  );
  const handoffTotal = goals.length + requestCount;
  const recipientNames = new Map<string, string>();
  let hasFallbackRecipient = false;
  for (const handoff of options) {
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
  const handoffTargetText =
    recipientValues.length === 0
      ? t("web.spaceManage.removeSomeone.goToFallback")
      : recipientValues.length === 1 && !hasFallbackRecipient
        ? t("web.spaceManage.removeSomeone.goToOne", {
            total: handoffTotal,
            name: recipientValues[0],
          })
        : recipientValues.length === 1
          ? t("web.spaceManage.removeSomeone.goToOthers", {
              total: handoffTotal,
              name: recipientValues[0],
            })
          : t("web.spaceManage.removeSomeone.goToPeople", {
              total: handoffTotal,
              count: recipientValues.length + (hasFallbackRecipient ? 1 : 0),
            });

  const handoffTargetInline =
    recipientValues.length === 0
      ? t("web.spaceManage.removeSomeone.goToFallbackInline")
      : recipientValues.length === 1 && !hasFallbackRecipient
        ? t("web.spaceManage.removeSomeone.goToOneInline", {
            total: handoffTotal,
            name: recipientValues[0],
          })
        : recipientValues.length === 1
          ? t("web.spaceManage.removeSomeone.goToOthersInline", {
              total: handoffTotal,
              name: recipientValues[0],
            })
          : t("web.spaceManage.removeSomeone.goToPeopleInline", {
              total: handoffTotal,
              count: recipientValues.length + (hasFallbackRecipient ? 1 : 0),
            });

  const singleAffected = !agent && listed.length === 1 ? listed[0] : undefined;
  const agentOutcome = demoting
    ? t("web.spaceManage.removeSomeone.readsOnly")
    : t("web.spaceManage.removeSomeone.leavesSpace");
  const agentRow: ConfirmDialogRow | undefined = singleAffected
    ? [
        <span className={css.agentFact} key={singleAffected.agent.id}>
          <Agent {...singleAffected.agent} />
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
      : requestsWithdrawn > 0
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
    ...(agentRow ? [agentRow] : []),
    ...(canceledRow ? [canceledRow] : []),
    ...(handoffRow ? [handoffRow] : []),
  ].slice(0, 3);

  const description = leaving ? (
    <>
      {t("web.spaceManage.removeSomeone.leaveAccess")}
      {phone && tasksCanceled > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phoneCanceledTasks", {
            count: tasksCanceled,
          })}
        </>
      )}
      {phone && requestsWithdrawn > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phoneWithdrawn", {
            count: requestsWithdrawn,
          })}
        </>
      )}
      {phone && goalsReleased > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phonePursuits", {
            count: goalsReleased,
          })}
        </>
      )}
      {phone && plannedTasksReturned > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phonePlanned", {
            count: plannedTasksReturned,
          })}
        </>
      )}
      {phone && handoffTotal > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phoneHandoff", {
            items: t("web.spaceManage.removeSomeone.handoffCounts", {
              goals: goals.length,
              requests: requestCount,
            }),
            to: handoffTargetInline,
          })}
        </>
      )}
    </>
  ) : demoting ? (
    <>
      {phone
        ? t.rich("web.spaceManage.removeSomeone.viewerAccessPhone", {
            person: first,
            bdi,
          })
        : t.rich("web.spaceManage.removeSomeone.viewerAccess", {
            person: first,
            space,
            bdi,
          })}
      {phone && !agent && listed.length > 0 && (
        <>
          {" "}
          {t.rich("web.spaceManage.removeSomeone.phoneAgentReadsOnly", {
            count: listed.length,
            agent: listed[0]?.agent.name ?? "",
            bdi,
          })}
        </>
      )}
      {phone && tasksCanceled > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phoneCanceledTasks", {
            count: tasksCanceled,
          })}
        </>
      )}
      {phone && requestsWithdrawn > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phoneWithdrawn", {
            count: requestsWithdrawn,
          })}
        </>
      )}
      {phone && handoffTotal > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phoneHandoff", {
            items: t("web.spaceManage.removeSomeone.handoffCounts", {
              goals: goals.length,
              requests: requestCount,
            }),
            to: handoffTargetInline,
          })}
        </>
      )}
    </>
  ) : (
    <>
      {!agent && listed.length === 1 && listed[0]
        ? t.rich("web.spaceManage.removeSomeone.removeAccessWithAgent", {
            person: first,
            agent: listed[0].agent.name,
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
            })}
      {phone && tasksCanceled > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phoneCanceledTasks", {
            count: tasksCanceled,
          })}
        </>
      )}
      {phone && requestsWithdrawn > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phoneWithdrawn", {
            count: requestsWithdrawn,
          })}
        </>
      )}
      {phone && goalsReleased > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phonePursuits", {
            count: goalsReleased,
          })}
        </>
      )}
      {phone && plannedTasksReturned > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phonePlanned", {
            count: plannedTasksReturned,
          })}
        </>
      )}
      {phone && handoffTotal > 0 && (
        <>
          {" "}
          {t("web.spaceManage.removeSomeone.phoneHandoff", {
            items: t("web.spaceManage.removeSomeone.handoffCounts", {
              goals: goals.length,
              requests: requestCount,
            }),
            to: handoffTargetInline,
          })}
        </>
      )}
    </>
  );

  const details: ConfirmDialogSection[] = [];
  if (phone && desktopFacts.length > 0) {
    details.push({ id: "summary", heading: "", rows: desktopFacts });
  }
  for (const { agent: affected, effects } of listed) {
    const rows: ConfirmDialogRow[] = [];
    if (!agent && !demoting) {
      rows.push([
        t("web.spaceManage.removeSomeone.otherSpacesStay"),
        "",
        `other:${affected.id}`,
      ]);
    }
    for (const [index, effect] of effects.entries()) {
      rows.push([
        effect.label,
        "",
        `eff:${affected.id}:${String(index)}`,
      ]);
      for (const record of effect.records ?? []) {
        rows.push([record.title, "", `rec:${affected.id}:${record.id}`]);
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
  if (requestList.length > 0) {
    const reqRows: ConfirmDialogRow[] = [];
    for (const handoff of requestList) {
      reqRows.push([
        handoff.label,
        recipientControl(handoff),
        `req:${handoff.id}`,
      ]);
      for (const record of handoff.records ?? []) {
        reqRows.push([record.title, "", `req-rec:${handoff.id}:${record.id}`]);
      }
      if (handoff.note) {
        reqRows.push([handoff.note, "", `req-note:${handoff.id}`]);
      }
    }
    details.push({
      id: "requests",
      heading: t("web.spaceManage.removeSomeone.openRequestsPassingOn"),
      rows: reqRows,
    });
  }

  return (
    <ConfirmDialog
      {...presence}
      title={title}
      description={description}
      facts={phone ? [] : desktopFacts}
      details={details}
      presentation={phone ? "sheet" : "dialog"}
      confirmLabel={action}
      cancelLabel={cancel}
      tone={demoting ? "default" : "danger"}
      dismissible={!confirmPending}
      confirmDisabled={confirmPending}
      confirmLoading={confirmPending || undefined}
      confirmLoadingLabel={actionPlain}
      onOpenChange={(open, details) => {
        if (open || confirmPending) return;
        if (details.returnValue !== "confirm") {
          onClose();
          return;
        }
        details.cancel();
        onConfirm(recipients);
      }}
    >
      {previewUnavailable && (
        <Notice tone="warning">
          {t("web.spaceManage.removeSomeone.previewUnavailableWarning")}
        </Notice>
      )}
      {confirmError && !confirmPending && (
        <Notice role="alert" tone="danger" variant="tinted">
          {confirmError}
        </Notice>
      )}
    </ConfirmDialog>
  );
}
