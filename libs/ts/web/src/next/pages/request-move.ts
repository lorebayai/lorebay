import type { Translate } from "@lorebay/ui/messages";
import { personLabel } from "@lorebay/ui/person-label";

export type HandOffPerson = {
  id: string;
  name: string;
  former?: boolean;
};

export type HandOffEntry = {
  kind: "hand_off" | "reassigned" | "passed_on";
  from: HandOffPerson | null;
  to: HandOffPerson | null;
  by: HandOffPerson | null;
  reason: string;
  reason_code?: string | null;
  reason_values?: Record<string, unknown> | null;
  at: string;
  not_me: unknown;
};

const passedCodeKeys = {
  "request_passed.role_changed": {
    toYou: "web.requestMove.moved.roleChangedToYou",
    toOther: "web.requestMove.moved.roleChangedToOther",
    unassigned: "web.requestMove.moved.unassignedRoleChanged",
  },
  "request_passed.goal_accepted": {
    toYou: "web.requestMove.moved.goalAcceptedToYou",
    toOther: "web.requestMove.moved.goalAcceptedToOther",
    unassigned: "web.requestMove.moved.unassignedGoalAccepted",
  },
  "request_passed.member_removed": {
    toYou: "web.requestMove.moved.memberRemovedToYou",
    toOther: "web.requestMove.moved.memberRemovedToOther",
    unassigned: "web.requestMove.moved.unassignedMemberRemoved",
  },
  "request_passed.member_left": {
    toYou: "web.requestMove.moved.memberLeftToYou",
    toOther: "web.requestMove.moved.memberLeftToOther",
    unassigned: "web.requestMove.moved.unassignedMemberLeft",
  },
  "request_passed.person_removed": {
    toYou: "web.requestMove.moved.personRemovedToYou",
    toOther: "web.requestMove.moved.personRemovedToOther",
    unassigned: "web.requestMove.moved.unassignedPersonRemoved",
  },
  "request_passed.person_left": {
    toYou: "web.requestMove.moved.personLeftToYou",
    toOther: "web.requestMove.moved.personLeftToOther",
    unassigned: "web.requestMove.moved.unassignedPersonLeft",
  },
} as const;

function isolate(value: string): string {
  return value.startsWith("\u2068") && value.endsWith("\u2069")
    ? value
    : `\u2068${value}\u2069`;
}

function namedPerson(
  t: Translate,
  person: HandOffPerson | null | undefined,
): string {
  return person ? isolate(personLabel(t, person)) : "";
}

function passedMoveSentence(
  t: Translate,
  entry: HandOffEntry,
  reader?: string,
): string {
  const from = namedPerson(t, entry.from);
  const to = namedPerson(t, entry.to);
  const hasFrom = from ? "yes" : "no";
  const code = entry.reason_code;
  const known =
    code && Object.hasOwn(passedCodeKeys, code)
      ? passedCodeKeys[code as keyof typeof passedCodeKeys]
      : undefined;
  const reason = entry.reason ? isolate(entry.reason) : "";
  const hasReason = reason ? "yes" : "no";
  if (!entry.to) {
    return known
      ? t(known.unassigned, { hasFrom, from })
      : t("web.requestMove.moved.unassignedFallback", {
          hasFrom,
          from,
          hasReason,
          reason,
        });
  }
  const toYou = Boolean(reader && entry.to.id === reader);
  if (known) {
    return toYou
      ? t(known.toYou, { hasFrom, from })
      : t(known.toOther, { hasFrom, from, to });
  }
  return toYou
    ? t("web.requestMove.moved.passedFallbackToYou", {
        hasFrom,
        from,
        hasReason,
        reason,
      })
    : t("web.requestMove.moved.passedFallbackToOther", {
        hasFrom,
        from,
        to,
        hasReason,
        reason,
      });
}

function authoredMoveSentence(
  t: Translate,
  entry: HandOffEntry,
  reader?: string,
): string {
  const by = namedPerson(t, entry.by);
  const to = namedPerson(t, entry.to);
  const reason = entry.reason ? isolate(entry.reason) : "";
  const hasBy = by ? "yes" : "no";
  const hasReason = reason ? "yes" : "no";
  const toYou = Boolean(reader && entry.to?.id === reader);
  if (entry.kind === "reassigned") {
    return toYou
      ? t("web.requestMove.moved.reassignedToYou", {
          hasBy,
          by,
          hasReason,
          reason,
        })
      : t("web.requestMove.moved.reassignedToOther", {
          hasBy,
          by,
          to,
          hasReason,
          reason,
        });
  }
  return toYou
    ? t("web.requestMove.moved.handedOffToYou", {
        hasBy,
        by,
        hasReason,
        reason,
      })
    : t("web.requestMove.moved.handedOffToOther", {
        hasBy,
        by,
        to,
        hasReason,
        reason,
      });
}

export function movedReasonForRequest(
  t: Translate,
  open: boolean,
  handOffs: readonly HandOffEntry[] | undefined,
  reader?: string,
): string | undefined {
  if (!open || !handOffs?.length) return undefined;
  const latest = handOffs.at(-1);
  if (!latest) return undefined;
  return latest.kind === "passed_on"
    ? passedMoveSentence(t, latest, reader)
    : authoredMoveSentence(t, latest, reader);
}

export function handOffHistoryEntry(
  t: Translate,
  entry: HandOffEntry,
): { label: string; actor?: string; text: string } {
  const from = namedPerson(t, entry.from);
  const to = namedPerson(t, entry.to);
  const fullSentence =
    entry.kind === "passed_on" &&
    Boolean(
      entry.reason_code && Object.hasOwn(passedCodeKeys, entry.reason_code),
    );
  const reason = fullSentence
    ? passedMoveSentence(t, entry)
    : entry.reason
      ? isolate(entry.reason)
      : "";
  const text = fullSentence
    ? reason
    : from && to && reason
      ? t("web.requestMove.moved.historyChangeReason", { from, to, reason })
      : from && to
        ? t("web.requestMove.moved.historyChange", { from, to })
        : from && reason
          ? t("web.requestMove.moved.historyFromReason", { from, reason })
          : to && reason
            ? t("web.requestMove.moved.historyToReason", { to, reason })
            : ([from, to, reason].find(Boolean) ?? "");
  return {
    label: fullSentence
      ? ""
      : entry.kind === "hand_off"
        ? t("web.requestMove.moved.handedOffLabel")
        : entry.kind === "reassigned"
          ? t("web.requestMove.moved.reassignedLabel")
          : t("web.requestMove.moved.passedOnLabel"),
    actor: entry.by ? personLabel(t, entry.by) : undefined,
    text,
  };
}
