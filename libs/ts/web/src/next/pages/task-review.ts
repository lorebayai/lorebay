import { formats } from "@lorebay/ui/format";
import type {
  TaskDeclineReason,
  TaskDetail,
  TaskSummary,
  TaskResult,
  TaskResultVersion,
  TaskReturnTag,
  TaskReviewState,
  TaskVerdictResponse,
} from "../../api/tasks";
import type {
  Ask,
  LiveTaskResultBinding,
  Scene,
} from "../../views/spaces/tasks/task-page/model";
import type { EarlierVerdict } from "../../views/spaces/tasks/task-page/use-task";
import {
  canActInSpace,
  type TaskClock,
  type TaskSpaceAccess,
} from "./task-projection";

export const RETURN_TAG_LABELS: Record<TaskReturnTag, string> = {
  has_errors: "Has errors",
  incomplete: "Incomplete",
  needs_evidence: "Needs evidence",
};

export const DECLINE_REASON_LABELS: Record<TaskDeclineReason, string> = {
  duplicate: "Duplicate",
  not_needed: "Not needed",
  wrong_approach: "Wrong approach",
};

function day(at: string, { locale, now, timeZone }: TaskClock) {
  return formats(locale, timeZone).date(at, now);
}

function age(at: string, { locale, now }: TaskClock) {
  const minutes = Math.max(0, Math.floor((now - Date.parse(at)) / 60_000));
  return formats(locale).age(minutes, "words");
}

function firstName(name: string) {
  return name.split(" ")[0] ?? name;
}

export function standingVerdict(
  verdicts: readonly TaskVerdictResponse[],
  version: number,
  review: TaskReviewState | null,
): TaskVerdictResponse | undefined {
  if (!review || review === "unreviewed" || version <= 0) return undefined;
  return verdicts
    .filter(
      (item) =>
        item.version === version && item.verdict === review && !item.voided_by,
    )
    .reduce<TaskVerdictResponse | undefined>(
      (best, next) => (!best || next.sequence > best.sequence ? next : best),
      undefined,
    );
}

/** The agent that has the task, or else the one that planned it. */
export function latestAgent(task: TaskSummary) {
  return task.agent_name === null
    ? {
        id: task.planner_agent_id,
        name: task.planner_agent_name,
        harness: task.planner_agent_vendor?.name,
      }
    : {
        id: task.agent_id,
        name: task.agent_name,
        harness: task.agent_vendor?.name,
      };
}

export function returnedSponsorAsk(
  task: TaskDetail,
  standing: TaskVerdictResponse | undefined,
  isSponsor: boolean,
  isCurrentSelection: boolean,
  clock: TaskClock,
  taskHref?: string,
): Ask | undefined {
  if (
    !isCurrentSelection ||
    task.state !== "done" ||
    task.review !== "changes_requested" ||
    !isSponsor
  )
    return undefined;
  const { name: agent, harness } = latestAgent(task);
  const target = taskHref ? `${task.key}: ${taskHref}` : task.key;
  const tagKey = task.return_tag ?? standing?.tag;
  const tag = tagKey ? RETURN_TAG_LABELS[tagKey] : undefined;
  const reason = (task.review_reason ?? standing?.reason)?.trim();
  const text = [
    `Take the next attempt on ${target}.`,
    tag && `Tag: ${tag}.`,
    reason && `Reason: ${reason}.`,
  ]
    .filter(Boolean)
    .join(" ");
  return {
    taskId: task.task_id,
    spaceId: task.space.id,
    id: "returned-prompt",
    kind: "prompt",
    who: standing?.by.name ?? agent ?? task.person,
    harness: standing ? undefined : harness,
    verb: "returned",
    age: age(standing?.at ?? task.state_changed_at, clock),
    title: agent ? `Continue with ${agent}` : "Take the next attempt",
    short: agent ? `Continue with ${agent}` : "Take the next attempt",
    act: "Continue",
    prompt: {
      button: agent
        ? `Copy a prompt for ${agent}`
        : "Copy a prompt to continue",
      text,
      hint: "Paste it in your agent chat.",
    },
  };
}

export function mergeEarlierVerdicts(
  task: TaskDetail,
  selected: TaskResultVersion | undefined,
  historyRows: readonly TaskResultVersion[],
  standingId: string | undefined,
  clock: TaskClock,
): EarlierVerdict[] {
  const maxVersion = selected ? selected.version : task.result_version;
  const byId = new Map<string, TaskVerdictResponse>();
  for (const row of historyRows) {
    for (const verdict of row.verdicts) byId.set(verdict.id, verdict);
  }
  for (const verdict of task.verdicts) {
    byId.set(verdict.id, verdict);
  }
  return [...byId.values()]
    .filter(
      (item) =>
        item.id !== standingId &&
        (maxVersion === 0 || item.version <= maxVersion),
    )
    .sort((a, b) =>
      b.version !== a.version ? b.version - a.version : b.sequence - a.sequence,
    )
    .map((item) => ({
      id: item.id,
      sequence: item.sequence,
      review: item.verdict,
      who: item.by.name,
      version: item.version,
      when: day(item.at, clock),
      at: item.at,
      words: item.words,
      channel: item.channel,
      relayQuote: item.relay?.quote ?? undefined,
      relayBy: item.relay?.sponsor.name,
      relayAttribution: item.relay?.attribution ?? undefined,
      voidedBy: item.voided_by ?? undefined,
      reason: item.reason ?? undefined,
      tag: item.tag ? RETURN_TAG_LABELS[item.tag] : undefined,
      declineReason: item.decline_reason
        ? DECLINE_REASON_LABELS[item.decline_reason]
        : undefined,
      declineOfKey: item.decline_of?.key,
    }));
}

export interface CompletedReviewProjection {
  attempt: number;
  version: number;
  maker: string;
  makerHarness?: string;
  result: TaskResult | null;
  status: Pick<
    Scene,
    | "kind"
    | "tone"
    | "word"
    | "face"
    | "why"
    | "statusBy"
    | "standingVerdictId"
    | "verdictChannel"
    | "verdictRelayQuote"
    | "verdictRelayBy"
    | "verdictRelayAttribution"
    | "verdictWords"
    | "noReviewerReason"
  >;
  verdictReason?: string;
  ask?: Ask;
  standing?: TaskVerdictResponse;
  canAccept: boolean;
  canDecideResult: boolean;
  canAnswer: boolean;
  acceptanceAuthority?: string;
  waitingOnReviewer?: string;
  liveResult?: LiveTaskResultBinding;
}

function taskVerdictAuthority(
  task: TaskDetail,
  reader: string | undefined,
  space: TaskSpaceAccess,
  {
    writable,
    selected,
    review,
    version,
  }: {
    writable: boolean;
    selected: TaskResultVersion | undefined;
    review: TaskReviewState | null;
    version: number;
  },
) {
  const effectiveReview = review ?? "unreviewed";
  const revision = selected
    ? selected.review_revision
    : (task.review_revision ?? null);
  const writableLatest =
    writable &&
    !selected &&
    task.state === "done" &&
    task.result !== null &&
    version > 0 &&
    version === task.result_version &&
    revision !== null &&
    revision >= 0 &&
    reader !== undefined &&
    canActInSpace(space);
  if (!writableLatest || effectiveReview === "declined") {
    return {
      canDecideResult: false,
      canAccept: false,
      acceptanceAuthority: undefined,
      liveResult: undefined,
    };
  }
  const ownPartyContributor =
    space.role === "contributor" && reader === task.person_id;
  const canAccept = effectiveReview !== "accepted" && !ownPartyContributor;
  const acceptanceAuthority =
    effectiveReview !== "accepted" && ownPartyContributor
      ? `An owner or admin of ${task.space.name} may accept it.`
      : undefined;
  return {
    canDecideResult: true,
    canAccept,
    acceptanceAuthority,
    liveResult: {
      spaceId: task.space.id,
      taskId: task.task_id,
      version,
      reviewRevision: revision,
    },
  };
}

export function projectCompletedReview(
  task: TaskDetail,
  {
    selected,
    reader,
    space,
    writable,
    isSponsor,
    clock,
    taskHref,
  }: {
    selected: TaskResultVersion | undefined;
    reader: string | undefined;
    space: TaskSpaceAccess;
    writable: boolean;
    isSponsor: boolean;
    clock: TaskClock;
    taskHref?: string;
  },
): CompletedReviewProjection {
  const version = selected ? selected.version : task.result_version;
  const attempt = selected ? selected.version : task.attempt;
  const latest = latestAgent(task);
  const maker = selected ? selected.agent_name : (latest.name ?? task.person);
  const makerHarness = selected ? selected.agent_vendor?.name : latest.harness;
  const result = selected ? selected.result : task.result;
  const review = selected ? selected.review : task.review;
  const reviewWords = selected ? selected.review_words : task.review_words;
  const verdicts = selected ? selected.verdicts : task.verdicts;
  const standing = standingVerdict(verdicts, version, review);
  const finishedAt = selected ? selected.created_at : task.state_changed_at;
  const on = day(finishedAt, clock);
  const reviewReason =
    (!selected ? task.review_reason : undefined) ??
    standing?.reason ??
    undefined;
  const authority = taskVerdictAuthority(task, reader, space, {
    writable,
    selected,
    review,
    version,
  });

  if (review === "accepted") {
    return {
      attempt,
      version,
      maker,
      makerHarness,
      result,
      standing,
      verdictReason: reviewReason,
      ...authority,
      canAnswer: false,
      status: {
        kind: "delivered",
        tone: "ok",
        word: "Accepted",
        why: standing
          ? `${standing.words} · ${day(standing.at, clock)}`
          : (reviewWords ?? `Accepted on ${on}`),
        statusBy: standing?.by.name,
        standingVerdictId: standing?.id,
        verdictChannel: standing?.channel,
        verdictRelayQuote: standing?.relay?.quote ?? undefined,
        verdictRelayBy: standing?.relay?.sponsor.name,
        verdictRelayAttribution: standing?.relay?.attribution ?? undefined,
        verdictWords: Boolean(standing),
      },
    };
  }

  if (review === "changes_requested") {
    const tagKey = standing?.tag ?? (!selected ? task.return_tag : null);
    const tagLabel = tagKey ? RETURN_TAG_LABELS[tagKey] : undefined;
    const when = standing ? day(standing.at, clock) : on;
    return {
      attempt,
      version,
      maker,
      makerHarness,
      result,
      standing,
      verdictReason: reviewReason,
      ...authority,
      canAnswer: false,
      ask: returnedSponsorAsk(
        task,
        standing,
        isSponsor,
        !selected,
        clock,
        taskHref,
      ),
      status: {
        kind: "delivered",
        tone: "risk",
        word: "Returned",
        why: standing
          ? [`${standing.by.name}, ${when}`, tagLabel]
              .filter(Boolean)
              .join(" · ")
          : [tagLabel, reviewWords, when].filter(Boolean).join(" · "),
        statusBy: standing?.by.name,
        standingVerdictId: standing?.id,
        verdictChannel: standing?.channel,
        verdictRelayQuote: standing?.relay?.quote ?? undefined,
        verdictRelayBy: standing?.relay?.sponsor.name,
        verdictRelayAttribution: standing?.relay?.attribution ?? undefined,
        verdictWords: Boolean(standing),
      },
    };
  }

  if (review === "declined") {
    const declineLabel = standing?.decline_reason
      ? DECLINE_REASON_LABELS[standing.decline_reason]
      : undefined;
    return {
      attempt,
      version,
      maker,
      makerHarness,
      result,
      standing,
      verdictReason: reviewReason,
      ...authority,
      canAnswer: false,
      status: {
        kind: "delivered",
        tone: "quiet",
        word: "Declined",
        why: standing
          ? `${standing.words} · ${day(standing.at, clock)}`
          : (reviewWords ??
            [declineLabel, `Declined on ${on}`].filter(Boolean).join(" · ")),
        statusBy: standing?.by.name,
        standingVerdictId: standing?.id,
        verdictChannel: standing?.channel,
        verdictRelayQuote: standing?.relay?.quote ?? undefined,
        verdictRelayBy: standing?.relay?.sponsor.name,
        verdictRelayAttribution: standing?.relay?.attribution ?? undefined,
        verdictWords: Boolean(standing),
      },
    };
  }

  const activeRequest =
    !selected && task.state === "done" ? task.review_request : null;
  if (activeRequest) {
    const waiter = activeRequest.waits_on;
    const waitAge = age(activeRequest.asked_at, clock);
    const waitsOnYou = Boolean(reader && waiter?.id === reader);
    const waiterText = waitsOnYou
      ? "Waiting on you"
      : waiter
        ? `Waiting on ${firstName(waiter.name)}`
        : "Waiting for reviewer";
    const firstOpen = result?.open[0]?.text.trim();
    const askText = firstOpen || result?.headline?.trim() || task.title;
    return {
      attempt,
      version,
      maker,
      makerHarness,
      result,
      ...authority,
      canAnswer: authority.canDecideResult && waitsOnYou,
      waitingOnReviewer:
        authority.canDecideResult && !waitsOnYou
          ? waiter
            ? `Waiting on ${firstName(waiter.name)}`
            : "Waiting for reviewer"
          : undefined,
      ask: {
        taskId: task.task_id,
        spaceId: task.space.id,
        id: activeRequest.id,
        kind: "verdict",
        version,
        who: maker,
        harness: makerHarness,
        verb: "asks",
        age: waitAge,
        title: askText,
        short: askText,
        act: "Review",
        answerer: waiter?.name,
        forReader: waitsOnYou,
      },
      status: {
        kind: "delivered",
        tone: "wait",
        word: "To review",
        face: !waitsOnYou ? waiter?.name : undefined,
        why: [waiterText, waitAge && `${waitAge} ago`, reviewWords]
          .filter(Boolean)
          .join(" · "),
      },
    };
  }

  if (reviewWords === "No reviewer yet" || (!selected && task.review_reason)) {
    return {
      attempt,
      version,
      maker,
      makerHarness,
      result,
      ...authority,
      canAnswer: false,
      status: {
        kind: "delivered",
        tone: "wait",
        word: "No reviewer yet",
        why:
          reviewWords && reviewWords !== "No reviewer yet"
            ? reviewWords
            : `Finished on ${on}`,
        noReviewerReason:
          reviewReason ??
          `Ask an owner or admin of ${task.space.name} to review this result.`,
      },
    };
  }

  const settledBy = task.state_changed_agent_name
    ? undefined
    : (task.state_changed_by ?? undefined);
  return {
    attempt,
    version,
    maker,
    makerHarness,
    result,
    ...authority,
    canAnswer: false,
    status: {
      kind: "delivered",
      tone: "ok",
      word: "Done",
      why:
        reviewWords && !reviewWords.startsWith("Delivered ")
          ? reviewWords
          : settledBy
            ? `${settledBy} finished it on ${on}`
            : `Finished on ${on}`,
      statusBy: !selected ? settledBy : undefined,
    },
  };
}
