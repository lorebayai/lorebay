import type { Translate } from "@lorebay/ui/messages";

import { unnamedComputer } from "../../account/accounts/sign-in/unnamed-computer";
import type { Outcome } from "./request";

// Stored decisions keep "Lorebay CLI", the name an unnamed computer had before.
const unnamedCli = [unnamedComputer.toLowerCase(), "lorebay cli"];

type DecisionChannel = {
  channel: string | null | undefined;
  channel_code?: string | null;
  channel_values?: Record<string, unknown>;
};

export function decisionChannel(stated: DecisionChannel) {
  const values = { device: "", custom: "" };
  if (stated.channel_code === "web") return { ...values, channel: "web" };
  if (stated.channel_code === "cli_sign_in") {
    const raw = stated.channel_values?.device;
    const device = typeof raw === "string" ? raw.trim() : "";
    return device && !unnamedCli.includes(device.toLowerCase())
      ? { ...values, channel: "cliDevice", device }
      : { ...values, channel: "cli" };
  }
  return stated.channel
    ? { ...values, channel: "other", custom: stated.channel }
    : { ...values, channel: "cli" };
}

/** A closed goal request's answer as one sentence, which lists and the pane show whole. */
export function goalOutcome(
  t: Translate,
  decision: "confirm_goal" | "not_yet_goal",
  answered: DecisionChannel & {
    you?: boolean;
    name?: string;
    reason?: string;
  },
): Outcome {
  const { you, name = "", reason = "" } = answered;
  const values = {
    ...decisionChannel(answered),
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
