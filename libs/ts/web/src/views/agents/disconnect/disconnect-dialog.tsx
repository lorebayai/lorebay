"use client";

import {
  ConfirmDialog,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import { useState } from "react";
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

type AgentScope = {
  namespace: string;
  work?: Work;
  remaining?: readonly string[];
  stopPrompt?: string;
} & (
  | { kind: "agent"; name: string }
  | { kind: "space"; name: string; space: string }
  | { kind: "all"; count: number }
);

type ToolScope = {
  kind: "sign-in" | "shared";
  tool: string;
  namespace: string;
  agents: readonly (Pick<AgentMarkProps, "name" | "harness" | "tone"> & {
    id: string;
    keepsWorking: boolean;
  })[];
  work?: Work;
};

export type DisconnectSubject = AgentScope | ToolScope;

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

type DisconnectSelection = {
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
          {...current}
          {...presence}
          phone={phone}
          offline={offline}
        />
      )}
    </ConfirmDialogPresence>
  );
}

function DisconnectConfirmation({
  subject,
  phone,
  offline,
  onClose,
  onConfirm,
  ...presence
}: DisconnectSelection &
  ConfirmationPresence & {
    phone: boolean;
    offline: boolean;
  }) {
  const [refused, setRefused] = useState(false);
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
      confirmDisabled={offline}
      presentation={phone ? "sheet" : "dialog"}
      title={title}
      cancelLabel={endsTool ? "Keep it" : `Keep ${name}`}
      confirmLabel={confirm}
      tone="danger"
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      onConfirm={async () => {
        if (offline) return false;
        setRefused(false);
        try {
          await onConfirm();
          return true;
        } catch {
          setRefused(true);
          return false;
        }
      }}
      description={
        refused ? (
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
