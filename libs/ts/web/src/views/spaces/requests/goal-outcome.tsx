import type { Translate } from "@lorebay/ui/messages";

import { unnamedComputer } from "../../account/accounts/sign-in/unnamed-computer";
import {
  channelArguments,
  type ChannelArguments,
} from "../knowledge/library/channel";
import type { Outcome } from "./request";

// Stored decisions keep "Lorebay CLI", the name an unnamed computer had before.
const unnamedCli = [unnamedComputer.toLowerCase(), "lorebay cli"];

type DecisionChannel = {
  channel?: string | null | undefined;
  channel_code?: string | null;
  channel_values?: Record<string, unknown>;
};

export function decisionChannel(stated: DecisionChannel): ChannelArguments {
  if (stated.channel_code === null) return channelArguments(undefined);
  const rawValues = stated.channel_values ?? {};
  const rawDevice = rawValues.device;
  const device = typeof rawDevice === "string" ? rawDevice.trim() : "";
  const values =
    stated.channel_code === "cli_sign_in" &&
    (!device || unnamedCli.includes(device.toLowerCase()))
      ? {}
      : rawValues;
  return channelArguments({
    code: stated.channel_code ?? "",
    values,
    words: stated.channel ?? "",
  });
}

export function channelWords(t: Translate, stated: DecisionChannel) {
  const where = decisionChannel(stated);
  return where.channel === "none" ? "" : t("web.requests.channel.words", where);
}

/** A closed goal request's answer as one sentence, which lists and the pane show whole. */
export function goalOutcome(
  t: Translate,
  decision: "confirm_goal" | "not_yet_goal",
  answered: DecisionChannel & {
    you?: boolean;
    name?: string;
    reason?: string;
    showChannelSeparately?: boolean;
  },
): Outcome {
  const { you, name = "", reason = "", showChannelSeparately } = answered;
  const where = decisionChannel(answered);
  const values = {
    ...where,
    channel: showChannelSeparately ? "none" : where.channel,
    actor: you ? "you" : name.trim() ? "named" : "someone",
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
    channel: showChannelSeparately
      ? t("web.requests.channel.words", where)
      : "",
    message: t.markup(words, { ...values, reason, bdi: (text) => text }),
    // A name or reason in the other direction keeps its own punctuation.
    rich: t.rich(words, {
      ...values,
      reason,
      bdi: (text) => <bdi>{text}</bdi>,
    }),
  };
}
