"use client";

import { useState, type ReactNode } from "react";
import { CopyButton } from "../../../primitives/copy-button";
import { ManualCopy } from "../../shared/manual-copy";
import type { RegistryAgent } from "./agent-registry";
import css from "./agent-departure-effects.module.css";

export type AgentDeparture = {
  agents: readonly Pick<
    RegistryAgent,
    "id" | "name" | "letter" | "tone" | "harness"
  >[];
  access: ReactNode;
  stops: readonly ReactNode[];
  stays: readonly ReactNode[];
  stopPrompt: string;
};

const agentNames = new Intl.ListFormat("en", { type: "conjunction" });

export function AgentDepartureEffects({
  departure,
}: {
  departure: AgentDeparture;
}) {
  const { agents, access, stops, stays, stopPrompt } = departure;
  const [copyFailed, setCopyFailed] = useState(false);
  const [manualAttempt, setManualAttempt] = useState(0);
  const names = agentNames.format(agents.map(({ name }) => name));

  return (
    <div className={css.effects}>
      <section>
        <h3>ACCESS</h3>
        <div>{access}</div>
      </section>
      <section>
        <h3>WHAT STOPS</h3>
        <ul>
          {stops.map((stop, index) => (
            <li key={index}>{stop}</li>
          ))}
        </ul>
      </section>
      <section>
        <h3>WHAT STAYS</h3>
        <ul>
          {stays.map((item, index) => (
            <li key={index}>{item}</li>
          ))}
        </ul>
      </section>
      <p>Lorebay can't stop an agent's own runtime.</p>
      <CopyButton
        label="Copy a stop prompt"
        hideIcon
        idleAccessibleLabel={`Copy a stop prompt for ${names}`}
        text={stopPrompt}
        size="sm"
        variant="secondary"
        failureAnnouncement=""
        onResult={(result) => {
          if (result === "failed") setManualAttempt((attempt) => attempt + 1);
          setCopyFailed(result === "failed");
        }}
      />
      {copyFailed && (
        <ManualCopy
          key={manualAttempt}
          value={stopPrompt}
          label="Stop prompt to copy by hand"
        />
      )}
    </div>
  );
}
