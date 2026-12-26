"use client";

import { useFormats } from "../../../format";
import { useTranslations } from "#translator";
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

function StopPrompt({ names, text }: { names: string; text?: string }) {
  const t = useTranslations();
  const [copyFailed, setCopyFailed] = useState(false);
  const [manualAttempt, setManualAttempt] = useState(0);
  return (
    <div className={css.stopPrompt}>
      <p>
        {t("ui.agents.agentDepartureDialog.lorebayCantStopAnAgents", {
          brand: t("brand"),
        })}
      </p>
      {text && (
        <>
          <CopyButton
            label={t("ui.agents.agentDepartureDialog.copyAStopPrompt")}
            hideIcon
            idleAccessibleLabel={t("ui.agents.agentDepartureDialog.copyFor", {
              names,
            })}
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
              label={t("ui.agents.agentDepartureDialog.stopPromptToCopyBy")}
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
  const t = useTranslations();
  const format = useFormats();
  const { organization, access = [], stopPrompt } = departure;
  const agents = departure.agents.map(({ sponsor, ...agent }) => ({
    ...agent,
    called: sponsor
      ? t("ui.agents.agentDepartureDialog.sponsorsAgent", {
          sponsor: `\u2068${sponsor}\u2069`,
          agent: `\u2068${agent.name}\u2069`,
        })
      : agent.name,
  }));
  const line = useRef<HTMLDivElement>(null);
  useEffect(() => {
    line.current?.scrollIntoView({ block: "nearest" });
  }, [outcome]);
  const count = agents.length;
  const few = count <= 2;
  const total = t("ui.agents.agentDepartureDialog.count", { count });
  const names = few
    ? format.list(
        agents.map(({ called }) => `\u2068${called}\u2069`),
        "and",
      )
    : total;
  const leaves =
    count === 1
      ? t("ui.agents.agentDepartureDialog.accessOne", {
          names,
          organization: `\u2068${organization}\u2069`,
        })
      : t("ui.agents.agentDepartureDialog.accessMany", {
          few: few ? "yes" : "no",
          names,
          organization: `\u2068${organization}\u2069`,
        });
  const stays = departure.stays ?? [
    t("ui.agents.agentDepartureDialog.sharedRecords"),
  ];
  return (
    <ConfirmDialog
      open={open}
      variant="counted-effects"
      layout="sectioned"
      presentation={presentation}
      tone="danger"
      title={t("ui.agents.agentDepartureDialog.title", {
        names,
        organization: `\u2068${organization}\u2069`,
      })}
      cancelLabel={t("ui.agents.agentDepartureDialog.keep", { names })}
      confirmLabel={t("ui.agents.agentDepartureDialog.confirm", {
        names: count === 1 ? names : total,
      })}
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
          heading: t("ui.agents.agentDepartureDialog.access"),
          contentStyle: "plain",
          content: [
            <DialogDescription key="leaves" render={<p />}>
              {leaves}
            </DialogDescription>,
            ...access.map((text, index) => <p key={index}>{text}</p>),
          ],
        },
        {
          heading: t("ui.agents.agentDepartureDialog.whatStops"),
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
                        : [t("ui.agents.agentDepartureDialog.noWork")]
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
          heading: t("ui.agents.agentDepartureDialog.whatStays"),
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
