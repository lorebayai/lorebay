"use client";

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
  return (
    <details className={css.consequenceGroup}>
      <summary>
        <span>{label}</span>
        <span className={css.show}>Show</span>
        <span className={css.hide}>Hide</span>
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
  const title = leaving
    ? `Leave ${space}?`
    : demoting
      ? `Make ${person.name} a Viewer?`
      : `Remove ${person.name} from ${space}?`;
  const access = leaving
    ? "If you leave, you’ll lose access. Your work stays attributed to you."
    : demoting
      ? `${first} can still read everything here and loses write access.`
      : `If you remove ${first}, they’ll lose access. Their work stays attributed to them.`;
  const action = leaving
    ? `Leave ${space}`
    : demoting
      ? `Make ${first} a Viewer`
      : `Remove ${first}`;
  const cancel = leaving
    ? "Keep my membership"
    : demoting
      ? `Keep ${first}’s role`
      : `Keep ${first}`;
  if (refusal)
    return (
      <Modal
        title={title}
        phone={phone}
        onClose={onClose}
        action={
          <Button size={phone ? "touch" : "lg"} onClick={onClose}>
            Back to members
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
            aria-label={`Pass to · ${handoff.label}`}
          >
            <SelectValue>{selected?.name}</SelectValue>
          </SelectTrigger>
          <SelectContent
            sheetTitle={phone ? `Pass ${handoff.label} to` : undefined}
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
      <span>{name ? `Pass to ${name}` : "Pass to people who may decide."}</span>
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
      presentation={phone ? "full" : "dialog"}
      confirmLabel={action}
      cancelLabel={cancel}
      tone={demoting ? "default" : "danger"}
      dismissible={!confirmPending}
      confirmDisabled={confirmPending}
      confirmLoading={confirmPending || undefined}
      confirmLoadingLabel={action}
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
          aria-label="Consequences"
          tabIndex={0}
        >
          {listed.length > 0 && (
            <section
              className={css.consequences}
              aria-label={agent ? "Effects" : "Agents affected"}
            >
              {!agent && (
                <h3>
                  {agents.length} {agents.length === 1 ? "agent" : "agents"}
                </h3>
              )}
              {listed.map(({ agent: affected, effects }) => (
                <div key={affected.id}>
                  {!agent && (
                    <div className={css.agentEffect}>
                      <Agent {...affected} label />
                      <span className={css.agentRoleOutcome}>
                        {demoting ? "Reads only" : "Disconnects"}
                      </span>
                    </div>
                  )}
                  {effects.length > 0 && (
                    <div className={css.agentEffects}>
                      {effects.map(({ label, records }) =>
                        records?.length ? (
                          <ConsequenceGroup key={label} label={label}>
                            <ul className={css.list}>
                              {records.map(({ id, title }) => (
                                <li key={id}>{title}</li>
                              ))}
                            </ul>
                          </ConsequenceGroup>
                        ) : (
                          <p key={label} className={css.effectLine}>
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
            <section className={css.consequences} aria-label="Goals passing on">
              {goals.some(
                (goal) =>
                  Boolean(goal.records?.length) ||
                  Boolean(goal.recipients?.length),
              ) ? (
                <ConsequenceGroup
                  label={`${String(goals.length)} ${goals.length === 1 ? "goal" : "goals"} passing on`}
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
                    {`${String(goals.length)} ${goals.length === 1 ? "goal" : "goals"} passing on`}
                  </h3>
                  <ul className={css.requestLines}>
                    {goals.map((goal) => (
                      <li key={goal.id}>
                        {goal.defaultName
                          ? `${goal.label} · Pass to ${goal.defaultName}`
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
              aria-label="Open requests passing on"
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
                  <h3>Open requests passing on</h3>
                  <ul className={css.requestLines}>
                    {requestList.map((handoff) => (
                      <li key={handoff.id}>
                        {handoff.defaultName &&
                        !handoff.label.includes(handoff.defaultName)
                          ? `${handoff.label} · Pass to ${handoff.defaultName}`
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
