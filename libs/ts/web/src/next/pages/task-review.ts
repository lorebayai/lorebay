import { agentName } from "../../agent-name";
import { formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type {
  TaskDeclineReason,
  TaskDetail,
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
import { channelWords } from "../../views/spaces/requests/goal-outcome";
import { taskAgent, taskOwnerSponsor } from "./tasks-data";
import type { ResolvedReview } from "./task-verdicts";

export function returnTagLabel(t: Translate, tag: TaskReturnTag): string {
  return t("web.tasks.taskReview.returnTag", { tag });
}

export function declineReasonLabel(
  t: Translate,
  reason: TaskDeclineReason,
): string {
  return t("web.tasks.taskReview.declineReason", { reason });
}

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

function nextAttemptAsk(
  t: Translate,
  task: TaskDetail,
  standing: TaskVerdictResponse | undefined,
  clock: TaskClock,
  taskShortLink?: string,
): Ask | undefined {
  const { name, harness } = taskAgent(task);
  const agent = task.agent_active === false ? undefined : name;
  const target =
    taskShortLink ??
    t("web.tasks.taskReview.returnedPromptTarget", {
      task: task.task_id,
      space: task.space.id,
    });
  const tagKey = task.return_tag ?? standing?.tag;
  const tag = tagKey ? returnTagLabel(t, tagKey) : undefined;
  const reason = (task.review_reason ?? standing?.reason)?.trim();
  const text = t("web.tasks.taskReview.returnedPrompt", {
    target,
    hasTag: tag ? "yes" : "no",
    tag: tag ?? "",
    hasReason: reason ? "yes" : "no",
    reason: reason ?? "",
  });
  return {
    taskId: task.task_id,
    spaceId: task.space.id,
    id: "returned-prompt",
    kind: "prompt",
    who: standing?.by.name ?? agent ?? task.person,
    harness: standing ? undefined : harness,
    verb: t("web.tasks.taskReview.returnedVerb"),
    age: age(standing?.at ?? task.state_changed_at, clock),
    title: agent
      ? t("web.tasks.taskReview.continueWithAgent", { agent })
      : t("web.tasks.taskReview.takeNextAttempt"),
    short: agent
      ? t("web.tasks.taskReview.continueWithAgent", { agent })
      : t("web.tasks.taskReview.takeNextAttempt"),
    act: t("web.tasks.taskReview.continueAct"),
    prompt: {
      button: agent
        ? t("web.tasks.taskReview.copyPromptForAgent", { agent })
        : t("web.tasks.taskReview.copyPromptToContinue"),
      text:
        task.agent_active === false && task.sponsor_can_rework
          ? t("web.tasks.taskReview.returnedPromptForSponsor", {
              sponsor: task.person_id,
              prompt: text,
            })
          : text,
      hint: agent
        ? t("web.tasks.taskPage.pasteInNamedAgentChat", { agent })
        : t("web.tasks.taskPage.pasteInAgentChat"),
    },
  };
}

export function projectEarlierVerdicts(
  t: Translate,
  verdicts: readonly TaskVerdictResponse[],
  clock: TaskClock,
): EarlierVerdict[] {
  return verdicts.map((item) => ({
    id: item.id,
    sequence: item.sequence,
    review: item.verdict,
    who: item.by.name,
    version: item.version,
    when: day(item.at, clock),
    at: item.at,
    words: item.words,
    channel: channelWords(t, item),
    relayQuote: item.relay?.quote ?? undefined,
    relayBy: item.relay?.sponsor.name,
    relayAttribution: item.relay?.attribution ?? undefined,
    voidedBy: item.voided_by ?? undefined,
    ownParty: item.own_party,
    reason: item.reason ?? undefined,
    tag: item.tag ? returnTagLabel(t, item.tag) : undefined,
    declineCode: item.decline_reason ?? undefined,
    declineReason: item.decline_reason
      ? declineReasonLabel(t, item.decline_reason)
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
  sceneStatus: Scene["status"];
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
    | "verdictState"
    | "verdictVersion"
    | "verdictOwnParty"
    | "verdictDate"
    | "verdictTag"
    | "verdictDeclineCode"
    | "verdictDeclineReason"
    | "verdictDeclineOfKey"
    | "noReviewerReason"
    | "settledAge"
  >;
  verdictReason?: string;
  ask?: Ask;
  canAccept: boolean;
  canDecideResult: boolean;
  canAnswer: boolean;
  acceptanceAuthority?: string;
  waitingOnReviewer?: string;
  liveResult?: LiveTaskResultBinding;
}

function taskVerdictAuthority(
  t: Translate,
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
      ? t("web.tasks.taskReview.acceptanceAuthority", {
          space: task.space.name,
        })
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
  t: Translate,
  task: TaskDetail,
  {
    selected,
    verdict,
    reader,
    space,
    writable,
    isSponsor,
    clock,
    taskShortLink,
  }: {
    selected: TaskResultVersion | undefined;
    verdict: ResolvedReview | undefined;
    reader: string | undefined;
    space: TaskSpaceAccess;
    writable: boolean;
    isSponsor: boolean;
    clock: TaskClock;
    taskShortLink?: string;
  },
): CompletedReviewProjection {
  const version = selected ? selected.version : task.result_version;
  const attempt = selected ? selected.version : task.attempt;
  const latest = taskAgent(task);
  const name = selected ? selected.agent_name : latest.name;
  const sponsor = taskOwnerSponsor(
    task,
    selected ? selected.agent_sponsor : latest.sponsor,
  );
  const maker = name ? agentName(t, name, sponsor, reader) : task.person;
  const makerHarness = selected ? selected.agent_vendor?.name : latest.harness;
  const result = selected ? selected.result : task.result;
  const review = verdict?.state ?? null;
  const reviewWords = verdict?.words;
  const standing = verdict?.standing;
  const finishedAt = selected ? selected.created_at : task.state_changed_at;
  const on = day(finishedAt, clock);
  const reviewReason =
    (!selected ? task.review_reason : undefined) ??
    standing?.reason ??
    undefined;
  const authority = taskVerdictAuthority(t, task, reader, space, {
    writable,
    selected,
    review,
    version,
  });

  const provenance = standing && {
    statusBy: standing.by.name,
    standingVerdictId: standing.id,
    verdictChannel: channelWords(t, standing),
    verdictRelayQuote: standing.relay?.quote ?? undefined,
    verdictRelayBy: standing.relay?.sponsor.name,
    verdictRelayAttribution: standing.relay?.attribution ?? undefined,
    verdictWords: true,
    verdictVersion: standing.version,
    verdictDate: day(standing.at, clock),
  };

  if (review === "accepted") {
    return {
      attempt,
      version,
      maker,
      makerHarness,
      result,
      verdictReason: reviewReason,
      ...authority,
      canAnswer: false,
      sceneStatus: "accepted",
      status: {
        kind: "delivered",
        tone: "ok",
        word: t("web.tasks.taskReview.statusAccepted"),
        why: standing
          ? `${standing.words} · ${day(standing.at, clock)}`
          : (reviewWords ?? t("web.tasks.taskReview.acceptedOn", { date: on })),
        settledAge: age(standing?.at ?? finishedAt, clock),
        ...provenance,
        verdictState: standing ? "accepted" : undefined,
        verdictOwnParty: standing?.own_party,
      },
    };
  }

  if (review === "changes_requested") {
    const tagKey = standing?.tag ?? (!selected ? task.return_tag : null);
    const tagLabel = tagKey ? returnTagLabel(t, tagKey) : undefined;
    const when = standing ? day(standing.at, clock) : on;
    return {
      attempt,
      version,
      maker,
      makerHarness,
      result,
      verdictReason: reviewReason,
      ...authority,
      canAnswer: false,
      sceneStatus: "returned",
      ask:
        !selected &&
        writable &&
        canActInSpace(space) &&
        (isSponsor || task.agent_active === false)
          ? nextAttemptAsk(t, task, standing, clock, taskShortLink)
          : undefined,
      status: {
        kind: "delivered",
        tone: "risk",
        word: t("web.tasks.taskReview.statusReturned"),
        why: standing
          ? [
              t("web.tasks.taskReview.standingNameDate", {
                name: standing.by.name,
                date: when,
              }),
              tagLabel,
            ]
              .filter(Boolean)
              .join(" · ")
          : [tagLabel, reviewWords, when].filter(Boolean).join(" · "),
        settledAge: age(standing?.at ?? finishedAt, clock),
        ...provenance,
        verdictState: standing ? "changes_requested" : undefined,
        verdictTag: standing ? tagLabel : undefined,
      },
    };
  }

  if (review === "declined") {
    const declineLabel = standing?.decline_reason
      ? declineReasonLabel(t, standing.decline_reason)
      : undefined;
    return {
      attempt,
      version,
      maker,
      makerHarness,
      result,
      verdictReason: reviewReason,
      ...authority,
      canAnswer: false,
      sceneStatus: "declined",
      status: {
        kind: "delivered",
        tone: "quiet",
        word: t("web.tasks.taskReview.statusDeclined"),
        why: standing
          ? `${standing.words} · ${day(standing.at, clock)}`
          : (reviewWords ??
            [declineLabel, t("web.tasks.taskReview.declinedOn", { date: on })]
              .filter(Boolean)
              .join(" · ")),
        settledAge: age(standing?.at ?? finishedAt, clock),
        ...provenance,
        verdictState: standing ? "declined" : undefined,
        verdictDeclineCode: standing?.decline_reason ?? undefined,
        verdictDeclineReason: standing ? declineLabel : undefined,
        verdictDeclineOfKey: standing?.decline_of?.key,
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
      ? t("web.tasks.taskReview.waitingOnYou")
      : waiter
        ? t("web.tasks.taskReview.waitingOnPerson", {
            name: firstName(waiter.name),
          })
        : t("web.tasks.taskReview.waitingForReviewer");
    const askText = result?.headline?.trim() || "";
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
            ? t("web.tasks.taskReview.waitingOnPerson", {
                name: firstName(waiter.name),
              })
            : t("web.tasks.taskReview.waitingForReviewer")
          : undefined,
      ask: {
        taskId: task.task_id,
        spaceId: task.space.id,
        id: activeRequest.id,
        kind: "verdict",
        version,
        who: maker,
        harness: makerHarness,
        verb: t("web.tasks.taskReview.asksVerb"),
        age: waitAge,
        title: askText,
        short: askText,
        act: t("web.tasks.taskReview.reviewAct"),
        answerer: waiter?.name,
        forReader: waitsOnYou,
      },
      sceneStatus: "to review",
      status: {
        kind: "delivered",
        tone: "wait",
        word: t("web.tasks.taskReview.statusToReview"),
        face: !waitsOnYou ? waiter?.name : undefined,
        why: [
          waiterText,
          waitAge && t("web.tasks.taskReview.ageAgo", { age: waitAge }),
        ]
          .filter(Boolean)
          .join(" · "),
      },
    };
  }

  if (!selected && task.review_reason) {
    return {
      attempt,
      version,
      maker,
      makerHarness,
      result,
      ...authority,
      canAnswer: false,
      sceneStatus: "delivered",
      status: {
        kind: "delivered",
        tone: "ok",
        word: t("web.tasks.taskReview.statusDone"),
        why: task.used_by
          ? t("web.tasks.taskReview.finishedOnUsedBy", {
              date: on,
              agent: agentName(
                t,
                task.used_by.name,
                task.used_by.sponsor,
                reader,
              ),
            })
          : t("web.tasks.taskReview.finishedOn", { date: on }),
        noReviewerReason: t("web.tasks.taskReview.noReviewerReason"),
      },
    };
  }

  const isDirectCurrentDelivery =
    !selected &&
    !task.review_request &&
    !task.review_reason &&
    !task.planner &&
    !task.planner_agent_name;
  const settledBy = task.state_changed_agent_name
    ? undefined
    : (task.state_changed_by ?? undefined);
  const directUsedBy = isDirectCurrentDelivery ? task.used_by : null;
  return {
    attempt,
    version,
    maker,
    makerHarness,
    result,
    ...authority,
    canAnswer: false,
    sceneStatus: "delivered",
    status: {
      kind: "delivered",
      tone: "ok",
      word: t("web.tasks.taskReview.statusDone"),
      why:
        !isDirectCurrentDelivery && reviewWords
          ? reviewWords
          : directUsedBy
            ? t("web.tasks.taskReview.finishedOnUsedBy", {
                date: on,
                agent: agentName(
                  t,
                  directUsedBy.name,
                  directUsedBy.sponsor,
                  reader,
                ),
              })
            : settledBy
              ? t("web.tasks.taskReview.finishedByOn", {
                  person: settledBy,
                  date: on,
                })
              : t("web.tasks.taskReview.finishedOn", { date: on }),
      statusBy: !selected && !directUsedBy ? settledBy : undefined,
    },
  };
}
