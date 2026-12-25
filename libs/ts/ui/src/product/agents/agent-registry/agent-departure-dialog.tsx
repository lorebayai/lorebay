"use client";

import { DialogDescription } from "@ui-sdk/react/dialog";
import { useEffect, useRef, useState } from "react";
import { ConfirmDialog } from "../../../patterns/confirm-dialog";
import { OutcomeLine, type WriteOutcome } from "../../../patterns/outcome-line";
import { CopyButton } from "../../../primitives/copy-button";
import { AgentFace, type AgentIdentity } from "../../widgets/at-work-now";
import { ManualCopy } from "../../shared/manual-copy";
import { HarnessLogo } from "../harness-logo";
import css from "./agent-departure-dialog.module.css";

export type AgentDeparture = {
  organization: string;
  /** Each agent with what stops for it, such as "1 working task canceled: T-65". */
  agents: readonly (AgentIdentity & {
    id: string;
    /** Give it only when another agent has the same name; the dialog then names the agent by it, such as "Sam Ortiz’s Harbor". */
    sponsor?: string;
    stops: readonly string[];
  })[];
  /** What happens to access beyond leaving every space. */
  access?: readonly string[];
  stays?: readonly string[];
  stopPrompt?: string;
};

const agentNames = new Intl.ListFormat("en", { type: "conjunction" });
const number = new Intl.NumberFormat("en-US");

function StopPrompt({ names, text }: { names: string; text?: string }) {
  const [copyFailed, setCopyFailed] = useState(false);
  const [manualAttempt, setManualAttempt] = useState(0);
  return (
    <div className={css.stopPrompt}>
      <p>Lorebay can’t stop an agent’s own runtime.</p>
      {text && (
        <>
          <CopyButton
            label="Copy a stop prompt"
            hideIcon
            idleAccessibleLabel={`Copy a stop prompt for ${names}`}
            text={text}
            size="sm"
            variant="secondary"
            failureAnnouncement=""
            onResult={(result) => {
              if (result === "failed")
                setManualAttempt((attempt) => attempt + 1);
              setCopyFailed(result === "failed");
            }}
          />
          {copyFailed && (
            <ManualCopy
              key={manualAttempt}
              value={text}
              label="Stop prompt to copy by hand"
            />
          )}
        </>
      )}
    </div>
  );
}

/** Confirms disconnecting one or more agents, listing what stops for each. */
export function AgentDepartureDialog({
  open = true,
  departure,
  outcome,
  disabled,
  onClose,
  onConfirm,
  finalFocus,
  presentation = "dialog",
}: {
  open?: boolean;
  departure: AgentDeparture;
  outcome?: WriteOutcome;
  disabled?: boolean;
  /** Runs when the person keeps the agents or presses Escape, never after a confirmed disconnect. */
  onClose: () => void;
  /** Resolves with whether every agent was disconnected; the dialog stays open until then, and the caller closes it on `true`. */
  onConfirm: () => Promise<boolean>;
  finalFocus: () => HTMLElement | null;
  presentation?: "dialog" | "full";
}) {
  const { organization, access = [], stopPrompt } = departure;
  const agents = departure.agents.map(({ sponsor, ...agent }) => ({
    ...agent,
    called: sponsor ? `${sponsor}’s ${agent.name}` : agent.name,
  }));
  const line = useRef<HTMLDivElement>(null);
  useEffect(() => {
    line.current?.scrollIntoView({ block: "nearest" });
  }, [outcome]);
  const count = agents.length;
  const few = count <= 2;
  const total = `${number.format(count)} agents`;
  const names = few
    ? agentNames.format(agents.map(({ called }) => called))
    : total;
  const leaves =
    count === 1
      ? `${names} leaves every space in ${organization}. Each sign-in that carries no other agent ends.`
      : `${few ? names : "They"} leave every space in ${organization}. Each of their sign-ins that carries no other agent ends.`;
  const stays = departure.stays ?? [
    "Every shared record they wrote, marked with the agent and its sponsor.",
  ];
  return (
    <ConfirmDialog
      open={open}
      variant="counted-effects"
      layout="sectioned"
      presentation={presentation}
      tone="danger"
      title={`Disconnect ${names} from ${organization}?`}
      cancelLabel={`Keep ${names}`}
      confirmLabel={`Disconnect ${count === 1 ? names : total}`}
      confirmDisabled={disabled}
      // Keeps focus on the button if the list goes offline; the pending action spins it.
      confirmLoading={false}
      finalFocus={finalFocus}
      onOpenChange={(next, { reason }) => {
        if (!next && reason !== "action") onClose();
      }}
      onConfirm={async () => {
        // A rejected action keeps the dialog open.
        if (!(await onConfirm()))
          throw new Error("Some agents weren't disconnected.");
      }}
      sections={[
        {
          heading: "Access",
          contentStyle: "plain",
          content: [
            <DialogDescription key="leaves" render={<p />}>
              {leaves}
            </DialogDescription>,
            ...access.map((text, index) => <p key={index}>{text}</p>),
          ],
        },
        {
          heading: "What stops",
          contentStyle: "plain",
          content: (
            <ul className={css.agents}>
              {agents.map((agent) => (
                <li key={agent.id}>
                  <AgentFace agent={agent} size="compact" />
                  <div>
                    <strong>
                      <bdi>{agent.called}</bdi>
                      {agent.harness && (
                        <>
                          {" "}
                          <HarnessLogo
                            harness={agent.harness}
                            namedBy={agent.called}
                            presentation="nested"
                          />
                        </>
                      )}
                    </strong>
                    <ul>
                      {(agent.stops.length
                        ? agent.stops
                        : ["No open work"]
                      ).map((stop, index) => (
                        <li key={index}>{stop}</li>
                      ))}
                    </ul>
                  </div>
                </li>
              ))}
            </ul>
          ),
        },
        {
          heading: "What stays",
          contentStyle: "plain",
          content: stays.map((text, index) => <p key={index}>{text}</p>),
        },
      ]}
    >
      <StopPrompt names={names} text={stopPrompt} />
      <OutcomeLine ref={line} className={css.outcome} outcome={outcome} />
    </ConfirmDialog>
  );
}
