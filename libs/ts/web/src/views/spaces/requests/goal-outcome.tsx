import type { Translate } from "@lorebay/ui/messages";

import { unnamedComputer } from "../../account/accounts/sign-in/unnamed-computer";
import type { Outcome } from "./request";

// Stored decisions keep "Lorebay CLI", the name an unnamed computer had before.
const unnamedCli = [
  "cli",
  `cli, ${unnamedComputer.toLowerCase()}`,
  "cli, lorebay cli",
];

/** The way a decision came in, as the messages select it; `custom` is one they have no words for. */
export function decisionChannel(stated: string | null | undefined) {
  const trimmed = stated?.trim() ?? "";
  const lower = trimmed.toLowerCase();
  const values = { channel: "cli", device: "", custom: "" };
  if (lower === "web" || lower === "on the web") values.channel = "web";
  else if (!trimmed || unnamedCli.includes(lower)) return values;
  else if (lower.startsWith("cli, ")) {
    values.device = trimmed.slice(5).trim();
    if (values.device) values.channel = "cliDevice";
  } else return { ...values, channel: "other", custom: trimmed };
  return values;
}

/** A closed goal request's answer as one sentence, which lists and the pane show whole. */
export function goalOutcome(
  t: Translate,
  decision: "confirm_goal" | "not_yet_goal",
  answered: {
    you?: boolean;
    name?: string;
    channel: string | null | undefined;
    reason?: string;
  },
): Outcome {
  const { you, name = "", channel, reason = "" } = answered;
  const values = {
    ...decisionChannel(channel),
    actor: you ? "you" : name ? "named" : "someone",
    name,
  };
  const confirmed = decision === "confirm_goal";
  const words = confirmed
    ? "web.requests.resolved.goalConfirmed"
    : "web.requests.resolved.goalNotYet";
  return {
    verb: confirmed ? "Confirmed" : "Not yet",
    actor: name || undefined,
    answer: "",
    // Empty, so a receipt doesn't say a second time where it was answered.
    channel: "",
    message: t.markup(words, { ...values, reason, bdi: (text) => text }),
    // A name or reason in the other direction keeps its own punctuation.
    rich: t.rich(words, {
      ...values,
      reason,
      bdi: (text) => <bdi>{text}</bdi>,
    }),
  };
}
