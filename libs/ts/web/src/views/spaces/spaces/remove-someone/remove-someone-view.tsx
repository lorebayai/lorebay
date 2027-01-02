"use client";

import { useTranslations } from "#translator";
import { Avatar, AvatarFallback, AvatarImage } from "@lorebay/ui/avatar";
import { Button } from "@lorebay/ui/button";
import {
  ChangeSummary,
  groupChangeRecipients,
  type ChangeSummaryItem,
  type ChangeSummaryPerson,
  type ChangeSummaryHandoffRow,
} from "@lorebay/ui/change-summary";
import {
  ConfirmDialog,
  type ConfirmDialogRow,
} from "@lorebay/ui/confirm-dialog";
import { useFormats } from "@lorebay/ui/format";
import { Notice } from "@lorebay/ui/notice";
import { personFirstName, personInitials } from "@lorebay/ui/person-initials";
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
import { Goal, Inbox } from "lucide-react";
import { useState, type ReactNode } from "react";
import {
  changeStops,
  closedChangeStops,
  type ChangeWork,
} from "../../../../shell/change-summary-facts";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
import type {
  MemberChange,
  RosterAgent,
  RosterPerson,
} from "../members/members-model";
import { PreviewChangedNotice } from "./preview-changed-notice";
import css from "./remove-someone-view.module.css";

type Recipient = Pick<
  ChangeSummaryPerson,
  "id" | "name" | "photo" | "username"
>;
const agentTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

export interface MemberHandoff {
  id: string;
  label: string;
  count?: number;
  defaultId?: string;
  defaultName?: string;
  defaultUsername?: string;
  note?: string;
  recipients?: readonly Recipient[];
}
export interface RemovalData {
  agents: readonly (ChangeWork & { agent: RosterAgent })[];
  goals: readonly MemberHandoff[];
  requests?: MemberHandoff;
  requestGroups?: readonly MemberHandoff[];
  requestOverride?: MemberHandoff;
  serverLines?: readonly string[];
  /** Withdrawn offers no agent's work counts. */
  requestsWithdrawn?: number;
  refusal?: string;
  refusalCode?: string;
  confirmation?: string;
  changed?: boolean;
}
export interface RemoveSomeoneViewProps {
  presence: ConfirmationPresence;
  space: string;
  phone: boolean;
  change: MemberChange;
  person: RosterPerson;
  readerId?: string;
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
  /** Gets only the recipients the person picked. */
  onConfirm: (recipients: Readonly<Record<string, string>>) => void;
  onRefreshPreview?: (recipients: Readonly<Record<string, string>>) => void;
  onRetryPreview?: () => void;
  onRestorePreview?: () => void;
}

function RecipientValue({
  name,
  photo,
  showInitials = true,
}: Pick<Recipient, "name" | "photo"> & { showInitials?: boolean }) {
  return (
    <span className={css.recipientValue}>
      {(photo || showInitials) && (
        <Avatar size="xs" aria-hidden="true">
          {photo && <AvatarImage src={photo} alt="" />}
          {showInitials && (
            <AvatarFallback>{personInitials(name)}</AvatarFallback>
          )}
        </Avatar>
      )}
      <bdi>{name}</bdi>
    </span>
  );
}

export function RemoveSomeoneView({
  presence,
  space,
  phone,
  change,
  person,
  readerId,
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
  const format = useFormats();
  const questionPhone = usePhonePreference() === true;
  const {
    agents,
    goals,
    requests,
    requestGroups,
    requestOverride,
    serverLines,
    requestsWithdrawn: offersWithdrawn = 0,
    refusal,
  } = data;
  // Only an agent's own role change lists the subject among its agents.
  const agent = agents.find((entry) => entry.agent.id === person.id)?.agent;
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
  // The server fills the rest, so a stale default is never sent as a pick.
  function pickedOnly(picks: Readonly<Record<string, string>>) {
    return Object.fromEntries(
      Object.entries(picks).filter(([handoffId, value]) =>
        selectable.some(
          ({ id, recipients }) =>
            id === handoffId &&
            recipients?.some((recipient) => recipient.id === value),
        ),
      ),
    );
  }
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
      onRefreshPreview(pickedOnly(next));
    }
  }

  function selectedRecipient(handoff: MemberHandoff) {
    const selectedId = recipients[handoff.id];
    const match = handoff.recipients?.find(({ id }) => id === selectedId);
    if (match) return match;
    if (handoff.defaultId && handoff.defaultName) {
      return {
        id: handoff.defaultId,
        name: handoff.defaultName,
        username: handoff.defaultUsername,
      };
    }
    return undefined;
  }

  function recipientControl(handoff: MemberHandoff) {
    if (handoff.recipients?.length) {
      // A goal's suggested person shows by name, even one the list no longer offers.
      const selected =
        handoff.id === "requests"
          ? handoff.recipients.find(({ id }) => id === recipients.requests)
          : selectedRecipient(handoff);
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
            disabled={confirmPending}
            aria-label={t("web.spaceManage.removeSomeone.passToLabel", {
              label: `\u2068${handoff.label}\u2069`,
            })}
          >
            <SelectValue>
              {selected ? (
                <RecipientValue {...selected} />
              ) : (
                t("web.spaceManage.removeSomeone.requestOverrideCurrent")
              )}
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
              {handoff.recipients.map((recipient) => (
                <SelectItem
                  value={recipient.id}
                  key={recipient.id}
                  label={recipient.name}
                >
                  <RecipientValue {...recipient} showInitials={false} />
                </SelectItem>
              ))}
            </SelectList>
          </SelectContent>
        </Select>
      );
    }
    return <span>{t("web.spaceManage.removeSomeone.passToPeople")}</span>;
  }

  const fixedRecipients: [ChangeSummaryPerson, ChangeSummaryItem][] = [];
  const handoffs: ChangeSummaryHandoffRow[] = [];

  function addHandoff(handoff: MemberHandoff, kind: "goal" | "requests") {
    const recipient = selectedRecipient(handoff);
    const id = `${kind}:${handoff.id}`;
    if (!handoff.recipients?.length && recipient) {
      fixedRecipients.push([
        { ...recipient, isYou: recipient.id === readerId },
        { id, kind, label: handoff.label },
      ]);
    } else {
      handoffs.push({
        id,
        icon: kind === "goal" ? Goal : Inbox,
        label: <bdi>{handoff.label}</bdi>,
        control: recipientControl(handoff),
        note: handoff.note,
      });
    }
  }

  for (const goal of goals) addHandoff(goal, "goal");
  for (const request of requestList) addHandoff(request, "requests");
  if (requestOverride) {
    handoffs.push({
      id: "requests:override",
      icon: Inbox,
      label: t("web.spaceManage.removeSomeone.requestOverrideLabel"),
      control: recipientControl(requestOverride),
      note: requestOverride.note,
    });
  }

  const requestCount = requestList.reduce(
    (sum, group) => sum + (group.count ?? 1),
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

  const affected = agent ? [] : agents;
  const singleAffected = affected.length === 1 ? affected[0]?.agent : undefined;
  const stoppingAgents = agents
    .filter(
      (entry) =>
        !demoting ||
        entry.tasksCanceled ||
        entry.plannedTasksReturned ||
        entry.requestsWithdrawn ||
        entry.goalsReleased,
    )
    .map(({ agent: { id, name, harness, tint }, ...work }) => ({
      id,
      name,
      harness,
      tone: tint ? agentTones[tint] : undefined,
      ...work,
    }));
  const stops = changeStops(
    t,
    stoppingAgents,
    { requestsWithdrawn: offersWithdrawn },
    0,
  );
  const hasChanges = Boolean(
    fixedRecipients.length ||
    handoffs.length ||
    stoppingAgents.length ||
    offersWithdrawn,
  );
  const closedStops = closedChangeStops(t, format, { ...stops, agents: [] });
  const { tasksCanceled, requestsWithdrawn } = stops.totalWork;
  const workOutcome =
    tasksCanceled && requestsWithdrawn
      ? t("web.spaceManage.removeSomeone.phoneOutcomeBoth", {
          tasks: tasksCanceled,
          requests: requestsWithdrawn,
        })
      : tasksCanceled
        ? t("web.spaceManage.removeSomeone.phoneOutcomeTasks", {
            count: tasksCanceled,
          })
        : requestsWithdrawn
          ? t("web.spaceManage.removeSomeone.phoneOutcomeRequests", {
              count: requestsWithdrawn,
            })
          : closedStops.phone;
  const desktopFacts: ConfirmDialogRow[] = [];
  if (
    demoting &&
    affected.length &&
    handoffTotal &&
    tasksCanceled &&
    requestsWithdrawn
  ) {
    desktopFacts.push([workOutcome, undefined, "stopped-work"]);
  } else {
    if (tasksCanceled) {
      desktopFacts.push([
        t("web.spaceManage.removeSomeone.canceledTasksRow", {
          count: tasksCanceled,
        }),
        t("web.spaceManage.removeSomeone.canceled"),
        "canceled-tasks",
      ]);
    }
    if (requestsWithdrawn) {
      desktopFacts.push([
        t("web.spaceManage.removeSomeone.withdrawnRequestsRow", {
          count: requestsWithdrawn,
        }),
        t("web.spaceManage.removeSomeone.withdrawn"),
        "withdrawn-requests",
      ]);
    }
  }
  if (!tasksCanceled && !requestsWithdrawn && closedStops.fact.label) {
    desktopFacts.push([
      closedStops.fact.label,
      closedStops.fact.value,
      "stops",
    ]);
  }
  if (handoffTotal) {
    desktopFacts.push([
      t("web.spaceManage.removeSomeone.handoffCounts", {
        goals: goals.length,
        requests: requestCount,
      }),
      handoffTargetText,
      "passes",
    ]);
  }
  if (demoting && affected.length) {
    const agentRow: ConfirmDialogRow = [
      <span className={css.agentFact}>
        {singleAffected ? (
          <Agent {...singleAffected} label />
        ) : (
          t("web.spaceManage.removeSomeone.agentCount", {
            count: affected.length,
          })
        )}
      </span>,
      t("web.spaceManage.removeSomeone.readsOnly"),
      "agents",
    ];
    desktopFacts.unshift(agentRow);
  }

  // Departure previews send access first and retained work second.
  const [serverAccess, serverStays, ...serverNotes] = serverLines ?? [];
  const access = leaving
    ? questionPhone
      ? t("web.spaceManage.removeSomeone.leaveAccessPhone")
      : t.rich("web.spaceManage.removeSomeone.leaveAccess", { space, bdi })
    : demoting
      ? questionPhone
        ? t.rich("web.spaceManage.removeSomeone.viewerAccessPhone", {
            person: first,
            bdi,
          })
        : t.rich("web.spaceManage.removeSomeone.viewerAccess", {
            person: first,
            space,
            bdi,
          })
      : questionPhone
        ? t.rich("web.spaceManage.removeSomeone.removeAccessPhone", {
            person: first,
            bdi,
          })
        : t.rich("web.spaceManage.removeSomeone.removeAccess", {
            person: first,
            space,
            bdi,
          });
  const agentAccess = affected.length
    ? demoting
      ? questionPhone &&
        t.rich("web.spaceManage.removeSomeone.phoneAgentReadsOnly", {
          count: affected.length,
          agent: singleAffected?.name ?? "",
          bdi,
        })
      : singleAffected
        ? t.rich("web.spaceManage.removeSomeone.agentLosesAccessToo", {
            agent: singleAffected.name,
            bdi,
          })
        : t("web.spaceManage.removeSomeone.agentsLoseAccessToo", {
            count: affected.length,
          })
    : undefined;
  const target =
    !firstRecipient || hasFallbackRecipient
      ? t("web.spaceManage.removeSomeone.phoneTargetDeciders")
      : recipientValues.length === 1
        ? firstRecipient
        : t("web.spaceManage.removeSomeone.phoneTargetPeople", {
            count: recipientValues.length,
          });
  const phoneHandoffs = handoffTotal
    ? t("web.spaceManage.removeSomeone.phoneOutcomeHandoff", {
        goals: goals.length,
        requests: requestCount,
        target,
      })
    : undefined;

  const stays = leaving
    ? t("web.spaceManage.removeSomeone.staysLeave")
    : demoting
      ? t("web.spaceManage.removeSomeone.staysViewer")
      : t("web.spaceManage.removeSomeone.staysRemove");
  const description = (
    <>
      {serverAccess ?? access}
      {agentAccess && <> {agentAccess}</>}
      {questionPhone && workOutcome && <> {workOutcome}</>}
      {questionPhone && phoneHandoffs && <> {phoneHandoffs}</>}
      {!hasChanges && !demoting && (
        <>
          {" "}
          {serverStays ??
            (leaving
              ? t("web.spaceManage.removeSomeone.leaveNoChanges")
              : t("web.spaceManage.removeSomeone.removeNoChanges"))}
        </>
      )}
      {demoting && serverStays && <> {serverStays}</>}
      {serverNotes.map((line) => (
        <span key={line}> {line}</span>
      ))}
    </>
  );

  const previewBlocked = Boolean(leaving && (previewPending || previewError));
  const previewNotice =
    leaving && previewPending ? (
      <Notice role="status" tone="info">
        {t("web.spaceManage.removeSomeone.previewChecking")}
      </Notice>
    ) : leaving && previewError ? (
      <>
        <Notice role="alert" tone="warning" variant="tinted">
          {previewError}
        </Notice>
        <div className={css.previewActions}>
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
        </div>
      </>
    ) : undefined;
  const changedNotice =
    data.changed && !confirmPending && !previewBlocked && !confirmError ? (
      <PreviewChangedNotice />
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
      facts={questionPhone ? undefined : desktopFacts.slice(0, 3)}
      changes={
        hasChanges ? (
          <ChangeSummary
            passesOn={{
              recipients: groupChangeRecipients(fixedRecipients),
              handoffs,
            }}
            stops={stops}
            stays={stays}
          />
        ) : undefined
      }
      notice={
        errorNotice || previewNotice || changedNotice ? (
          <>
            {changedNotice}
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
        onConfirm(pickedOnly(chosen));
      }}
    />
  );
}
