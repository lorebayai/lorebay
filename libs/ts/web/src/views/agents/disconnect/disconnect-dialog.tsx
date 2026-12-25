"use client";

import {
  ConfirmDialog,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import { Notice } from "@lorebay/ui/notice";
import { Fragment, useEffect, useLayoutEffect, useRef, useState } from "react";
import { AgentPromptCopy } from "../join-prompt/join-view";
import { AgentMark, type AgentMarkProps } from "@lorebay/ui/agent-mark";
import {
  ConfirmDialogPresence,
  type ConfirmationPresence,
} from "../../../shell/confirm-dialog-presence";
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

function workSummary(work?: Work): ConfirmDialogSection[] {
  const future = (count: number, labels: readonly string[]) => {
    if (!labels.length || labels.length > 4) {
      return <p className={styles.stopValue}>{String(count)}</p>;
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
            {hidden} in {hidden === 1 ? "a private space" : "private spaces"}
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
            label:
              workingCount === 1
                ? "Working task canceled"
                : "Working tasks canceled",
            detail: future(workingCount, tasks),
          },
        ]
      : []),
    ...(plannedCount
      ? [
          {
            key: "planned",
            label:
              plannedCount === 1
                ? "Planned task returned for another agent"
                : "Planned tasks returned for other agents",
            detail: future(plannedCount, planned),
          },
        ]
      : []),
    ...(requests
      ? [
          {
            key: "requests",
            label: requests === 1 ? "Request withdrawn" : "Requests withdrawn",
            detail: (
              <p className={styles.stopValue}>
                {`${String(requests)} ${requests === 1 ? "request" : "requests"}`}
              </p>
            ),
          },
        ]
      : []),
  ];
  if (!goalsCount && !groups.length) return [];
  return [
    {
      heading: "What stops",
      content: (
        <>
          {goals.map((goal, index) => (
            <p key={`${String(index)}:${goal}`}>{goal} loses its agent.</p>
          ))}
          {hiddenGoals > 0 && (
            <p>
              {hiddenGoals === 1
                ? "1 goal in a private space loses its agent."
                : `${String(hiddenGoals)} goals in private spaces lose their agent.`}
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
}: {
  selection?: DisconnectSelection;
  phone: boolean;
  offline: boolean;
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
        />
      )}
    </ConfirmDialogPresence>
  );
}

function DisconnectConfirmation({
  selection,
  phone,
  offline,
  ...presence
}: ConfirmationPresence & {
  selection: DisconnectSelection;
  phone: boolean;
  offline: boolean;
}) {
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
  const name = endsTool
    ? ""
    : subject.kind === "all"
      ? "your agents"
      : subject.name;
  const room = endsTool
    ? ""
    : subject.kind === "space"
      ? subject.space
      : subject.namespace;
  const title = endsTool
    ? `Disconnect this ${subject.tool}?`
    : subject.kind === "space"
      ? `Remove ${name} from ${room}?`
      : subject.kind === "all"
        ? `Disconnect all your agents in ${room}?`
        : `Disconnect ${name} from ${room}?`;
  const confirm = endsTool
    ? "Disconnect this tool"
    : subject.kind === "space"
      ? `Remove ${name}`
      : `Disconnect ${name}`;

  return (
    <ConfirmDialog
      {...presence}
      className={endsTool ? styles.effects : undefined}
      variant="counted-effects"
      confirmDisabled={offline || dialog.blocked}
      confirmLoading={dialog.phase === "saving" || undefined}
      confirmLoadingLabel={
        subject.kind === "space" ? "Removing…" : "Disconnecting…"
      }
      presentation={phone ? "sheet" : "dialog"}
      title={title}
      cancelLabel={endsTool ? "Keep it" : `Keep ${name}`}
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
                heading: "Access",
                rows: [
                  [
                    subject.tool,
                    <Fragment key="ends">
                      1 <span className={styles.nowrap}>sign-in</span> ends
                    </Fragment>,
                  ],
                ],
              },
              {
                heading: "Agents affected",
                rows: subject.agents.map((agent) => {
                  const value = dialog.blocked ? (
                    <Fragment key="no-other">
                      No other <span className={styles.nowrap}>sign-in</span>{" "}
                      works for it
                    </Fragment>
                  ) : agent.keepsWorking ? (
                    <Fragment key="keeps-working">
                      Keeps working through another{" "}
                      <span className={styles.nowrap}>sign-in</span>
                    </Fragment>
                  ) : (
                    `Sign in again from ${subject.tool} to reach ${subject.namespace}`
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
              ...workSummary(subject.work),
            ]
          : [
              {
                heading: "Access",
                content: (
                  <>
                    <p>
                      {subject.kind !== "all"
                        ? `${name} loses access to ${room}.`
                        : `${String(subject.count)} ${subject.count === 1 ? "agent loses" : "agents lose"} access to ${room}.`}
                    </p>
                    <p>
                      {subject.kind !== "all"
                        ? `Lorebay can’t stop ${name}’s own runtime. Stopping happens in ${name}’s own chat.`
                        : "Lorebay can’t stop an agent’s own runtime. Stopping happens in each agent’s own chat."}
                    </p>
                    {subject.stopPrompt && (
                      <AgentPromptCopy
                        label="Copy a stop prompt"
                        text={subject.stopPrompt}
                        size={phone ? "touch" : "md"}
                        variant="secondary"
                        disabled={offline}
                      />
                    )}
                  </>
                ),
              },
              ...workSummary(subject.work),
              {
                heading: "What stays",
                content: (
                  <>
                    <p>
                      {subject.kind !== "all"
                        ? `${name}’s records keep their agent and sponsor.`
                        : "Existing records keep their agent and sponsor."}
                    </p>
                    {subject.remaining?.map((item) => (
                      <p key={item}>{item}</p>
                    ))}
                    <p>
                      To bring {name} back, paste a join prompt into chat after
                      reconnecting the tool if needed.
                    </p>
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
          {dialog.error ?? "Couldn’t disconnect. Try again."}
        </Notice>
      )}
    </ConfirmDialog>
  );
}
