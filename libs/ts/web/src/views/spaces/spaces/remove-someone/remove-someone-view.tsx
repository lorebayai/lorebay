"use client";

import { useTranslations } from "#translator";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";

import { Button } from "@lorebay/ui/button";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { Notice } from "@lorebay/ui/notice";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Agent, Face, Modal } from "@lorebay/ui/space-list";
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
  defaultId?: string;
  defaultName?: string;
  note?: string;
  records?: readonly { id: string; title: string }[];
  recipients?: readonly { id: string; name: string }[];
}
export interface RemovalData {
  agents: readonly { agent: RosterAgent; effects: readonly Effect[] }[];
  goals: readonly MemberHandoff[];
  requests?: MemberHandoff;
  requestGroups?: readonly MemberHandoff[];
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

function ConsequenceGroup({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  const t = useTranslations();
  return (
    <details className={css.consequenceGroup}>
      <summary>
        <span>{label}</span>
        <span className={css.show}>
          {t("web.spaceManage.removeSomeone.show")}
        </span>
        <span className={css.hide}>
          {t("web.spaceManage.removeSomeone.hide")}
        </span>
      </summary>
      {children}
    </details>
  );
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
  const { agents, goals, requests, requestGroups, refusal } = data;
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
          space: `\u2068${space}\u2069`,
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
          space,
          bdi,
        });
  const access = leaving
    ? t("web.spaceManage.removeSomeone.leaveAccess")
    : demoting
      ? t.rich("web.spaceManage.removeSomeone.viewerAccess", {
          person: first,
          bdi,
        })
      : t.rich("web.spaceManage.removeSomeone.removeAccess", {
          person: first,
          bdi,
        });
  const actionPlain = leaving
    ? t("web.spaceManage.removeSomeone.leaveActionPlain", {
        space: `\u2068${space}\u2069`,
      })
    : demoting
      ? t("web.spaceManage.removeSomeone.viewerActionPlain", {
          person: `\u2068${first}\u2069`,
        })
      : t("web.spaceManage.removeSomeone.removeActionPlain", {
          person: `\u2068${first}\u2069`,
        });
  const action = leaving
    ? t.rich("web.spaceManage.removeSomeone.leaveAction", { space, bdi })
    : demoting
      ? t.rich("web.spaceManage.removeSomeone.viewerAction", {
          person: first,
          bdi,
        })
      : t.rich("web.spaceManage.removeSomeone.removeAction", {
          person: first,
          bdi,
        });
  const cancel = leaving
    ? t("web.spaceManage.removeSomeone.leaveCancel")
    : demoting
      ? t.rich("web.spaceManage.removeSomeone.viewerCancel", {
          person: first,
          bdi,
        })
      : t.rich("web.spaceManage.removeSomeone.removeCancel", {
          person: first,
          bdi,
        });
  if (refusal)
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
  function recipient(handoff: MemberHandoff) {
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
            )
              setChosen((entries) => ({ ...entries, [handoff.id]: value }));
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
                  <Face name={name} size="sm" /> {name}
                </SelectItem>
              ))}
            </SelectList>
          </SelectContent>
        </Select>
      );
    }
    const selectedId = recipients[handoff.id];
    const name =
      selectedId === handoff.defaultId && handoff.defaultName
        ? handoff.defaultName
        : (handoff.recipients?.find(({ id }) => id === selectedId)?.name ??
          handoff.defaultName);
    return (
      <span>
        {name
          ? t.rich("web.spaceManage.removeSomeone.passTo", { name, bdi })
          : t("web.spaceManage.removeSomeone.passToPeople")}
      </span>
    );
  }
  return (
    <ConfirmDialog
      {...presence}
      title={title}
      description={
        <span className={css.access}>
          {agent ? <Agent {...agent} /> : <Face name={person.name} />}
          <span>{access}</span>
        </span>
      }
      layout={demoting ? "membership-departure" : undefined}
      presentation={phone ? (demoting ? "sheet" : "full") : "dialog"}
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
      {options.length + listed.length > 0 && (
        <div
          className={css.preview}
          data-phone={phone || undefined}
          role="region"
          aria-label={t("web.spaceManage.removeSomeone.consequences")}
          tabIndex={0}
        >
          {listed.length > 0 && (
            <section
              className={css.consequences}
              aria-label={
                agent
                  ? t("web.spaceManage.removeSomeone.effects")
                  : t("web.spaceManage.removeSomeone.agentsAffected")
              }
            >
              {!agent && (
                <h3>
                  {t("web.spaceManage.removeSomeone.agentCount", {
                    count: agents.length,
                  })}
                </h3>
              )}
              {listed.map(({ agent: affected, effects }) => (
                <div key={affected.id}>
                  {!agent && (
                    <div className={css.agentEffect}>
                      <Agent {...affected} label />
                      <span className={css.agentRoleOutcome}>
                        {demoting
                          ? t("web.spaceManage.removeSomeone.readsOnly")
                          : leaving
                            ? t("web.spaceManage.removeSomeone.leavesSpace")
                            : t(
                                "web.spaceManage.removeSomeone.removedFromSpace",
                              )}
                      </span>
                    </div>
                  )}
                  {(effects.length > 0 || (!agent && !demoting)) && (
                    <div className={css.agentEffects}>
                      {!agent && !demoting && (
                        <p className={css.effectLine}>
                          {t("web.spaceManage.removeSomeone.otherSpacesStay")}
                        </p>
                      )}
                      {effects.map(({ label, records }, index) =>
                        records?.length ? (
                          <ConsequenceGroup key={index} label={label}>
                            <ul className={css.list}>
                              {records.map(({ id, title }) => (
                                <li key={id}>{title}</li>
                              ))}
                            </ul>
                          </ConsequenceGroup>
                        ) : (
                          <p key={index} className={css.effectLine}>
                            {label}
                          </p>
                        ),
                      )}
                    </div>
                  )}
                </div>
              ))}
            </section>
          )}
          {!!goals.length && (
            <section
              className={css.consequences}
              aria-label={t("web.spaceManage.removeSomeone.goalsPassingOn")}
            >
              {goals.some(
                (goal) =>
                  Boolean(goal.records?.length) ||
                  Boolean(goal.recipients?.length),
              ) ? (
                <ConsequenceGroup
                  label={t(
                    "web.spaceManage.removeSomeone.goalsPassingOnCount",
                    {
                      count: goals.length,
                    },
                  )}
                >
                  <dl>
                    {goals.map((goal) => (
                      <div key={goal.id}>
                        <dt>{goal.label}</dt>
                        <dd>{recipient(goal)}</dd>
                      </div>
                    ))}
                  </dl>
                </ConsequenceGroup>
              ) : (
                <>
                  <h3>
                    {t("web.spaceManage.removeSomeone.goalsPassingOnCount", {
                      count: goals.length,
                    })}
                  </h3>
                  <ul className={css.requestLines}>
                    {goals.map((goal) => (
                      <li key={goal.id}>
                        {goal.defaultName
                          ? t.rich("web.spaceManage.removeSomeone.goalPassTo", {
                              goal: goal.label,
                              name: goal.defaultName,
                              bdi,
                            })
                          : goal.label}
                      </li>
                    ))}
                  </ul>
                </>
              )}
            </section>
          )}
          {requestList.length > 0 && (
            <section
              className={css.consequences}
              aria-label={t(
                "web.spaceManage.removeSomeone.openRequestsPassingOn",
              )}
            >
              {requestList.some(
                (handoff) =>
                  Boolean(handoff.records?.length) ||
                  Boolean(handoff.recipients?.length),
              ) ? (
                requestList.map((handoff) => (
                  <ConsequenceGroup key={handoff.id} label={handoff.label}>
                    {!!handoff.records?.length && (
                      <ul className={css.list}>
                        {handoff.records.map(({ id, title }) => (
                          <li key={id}>{title}</li>
                        ))}
                      </ul>
                    )}
                    {recipient(handoff)}
                    {handoff.note && <p>{handoff.note}</p>}
                  </ConsequenceGroup>
                ))
              ) : (
                <>
                  <h3>
                    {t("web.spaceManage.removeSomeone.openRequestsPassingOn")}
                  </h3>
                  <ul className={css.requestLines}>
                    {requestList.map((handoff) => (
                      <li key={handoff.id}>
                        {handoff.defaultName
                          ? t.rich(
                              "web.spaceManage.removeSomeone.requestPassTo",
                              {
                                request: handoff.label,
                                name: handoff.defaultName,
                                bdi,
                              },
                            )
                          : handoff.label}
                      </li>
                    ))}
                  </ul>
                </>
              )}
            </section>
          )}
        </div>
      )}
      {confirmError && !confirmPending && (
        <Notice role="alert" tone="danger" variant="tinted">
          {confirmError}
        </Notice>
      )}
    </ConfirmDialog>
  );
}
