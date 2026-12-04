"use client";

import {
  ConfirmDialog,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import { useLayoutEffect, useRef, useState } from "react";
import { AgentPromptCopy } from "../join-prompt/join-view";
import { AgentMark, type AgentMarkProps } from "@lorebay/ui/agent-mark";
import {
  ConfirmDialogPresence,
  type ConfirmationPresence,
} from "../../../shell/confirm-dialog-presence";

type Work = {
  goals?: readonly string[];
  working?: readonly string[];
  planned?: readonly string[];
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
  const future = (labels: readonly string[]) =>
    `${String(labels.length)}${labels.length <= 4 ? `: ${labels.join(", ")}` : ""}`;
  const tasks = work?.working ?? [];
  const planned = work?.planned ?? [];
  const goals = work?.goals ?? [];
  const requests = work?.requests ?? 0;
  const effects = [
    ...(tasks.length
      ? [["Working tasks canceled", future(tasks)] as const]
      : []),
    ...(planned.length
      ? [["Planned tasks returned for other agents", future(planned)] as const]
      : []),
    ...(requests ? [["Requests withdrawn", String(requests)] as const] : []),
  ];
  if (!goals.length && !effects.length) return [];
  return [
    {
      heading: "What stops",
      content: goals.map((goal) => <p key={goal}>{goal} loses its agent.</p>),
      rows: effects,
    },
  ];
}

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
  }>({ open, phase: "ready" });
  if (dialog.open !== open) setDialog({ open, phase: "ready" });

  const active = useRef<{ accepted: boolean }>(undefined);
  useLayoutEffect(() => {
    active.current = open ? { accepted: false } : undefined;
    return () => {
      active.current = undefined;
    };
  }, [open]);

  async function accept() {
    const intent = active.current;
    if (!intent || offline || intent.accepted) return;
    intent.accepted = true;
    setDialog({ open, phase: "saving" });
    try {
      await onConfirm();
    } catch {
      if (active.current === intent) {
        intent.accepted = false;
        setDialog({ open, phase: "refused" });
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
      variant="counted-effects"
      confirmDisabled={offline || dialog.phase === "saving"}
      presentation={phone ? "sheet" : "dialog"}
      title={title}
      cancelLabel={endsTool ? "Keep it" : `Keep ${name}`}
      confirmLabel={confirm}
      tone="danger"
      onOpenChange={(open, details) => {
        if (open) return;
        if (details.returnValue === "confirm") {
          details.cancel();
          void accept();
        } else onClose();
      }}
      description={
        dialog.phase === "refused" ? (
          <span role="alert">Couldn’t disconnect. Try again.</span>
        ) : undefined
      }
      sections={
        endsTool
          ? [
              { heading: "Access", rows: [[subject.tool, "1 sign-in ends"]] },
              {
                heading: "Agents affected",
                rows: subject.agents.map((agent) => {
                  const value = agent.keepsWorking
                    ? "Keeps working through another sign-in"
                    : `Sign in again from ${subject.tool} to reach ${subject.namespace}`;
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
                      <small>
                        To bring {name} back, paste a join prompt into chat
                        after reconnecting the tool if needed.
                      </small>
                    </p>
                  </>
                ),
              },
            ]
      }
    />
  );
}
