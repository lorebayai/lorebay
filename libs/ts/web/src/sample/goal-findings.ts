import type { CheckFinding } from "../views/spaces/goals/check-this/check-this-view";
import { type FileRecords } from "../views/spaces/files/file-view/file-record";
import { tombstoneWords } from "./file-tombstone";
import {
  sameCheckReview,
  type GoalCheck,
} from "../views/spaces/goals/goal-page/goal-model";
import {
  goalGates,
  hasReviewBasis,
  type GoalGate,
  type GoalListGoal,
  type GoalListRequest,
} from "../views/spaces/goals/goals-list/goals-list-model";
import { datedReadingWords, meetsTarget } from "@lorebay/ui/target-readings";
import type { GoalDraft } from "../views/spaces/goals/new-goal/new-goal-view";
import {
  gateWords,
  type GoalSetupDraft,
} from "../views/spaces/goals/new-goal/goal-setup-view";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import { world } from "@lorebay/ui/story-data";
import { formats } from "@lorebay/ui/format";
import { englishTranslator } from "./translator";
import { createContext, useRef, useState } from "react";
import { checkFindingAccess, goalNow } from "./goal";
import {
  crewProposals,
  proposalCheckProof,
  type RecordedProposal,
} from "./goal-proposals";

export const tokenFindingGoal = {
  id: "gid-token-finding",
  spaceId: "crew",
  ownerId: world.me.personal,
  key: "G-321",
  title: "Check the release asset bundle",
  owner: world.me.name,
  health: "On track",
  reason: "Release checklist ready · Nov 24",
  outcome:
    "Check the downloadable release assets before publishing the bundle.",
  due: "2026-11-30",
  checks: [
    {
      id: "C-1",
      number: "C-1",
      title: "Eight release assets checked",
      wordingVersion: "1",
      state: "claimed",
      finding:
        "The release bundle checklist records all eight assets as checked.",
      summary: "release-bot (Sam's token) says it passes",
      by: { kind: "channel", text: "Sam Ortiz via token release-bot" },
      observedOn: "Nov 24",
    },
    {
      id: "C-2",
      number: "C-2",
      title: "Release download opens",
      state: "unchecked",
      finding: "",
      defaultFinding: "not_checked_yet",
      summary: "",
      defaultSummary: true,
    },
  ],
} satisfies Omit<GoalListGoal, "href" | "agent">;

export type SavedGoalTerms = GoalDraft &
  Pick<GoalListGoal, "gate"> &
  Pick<GoalSetupDraft, "period"> & {
    checkRecords?: GoalSetupDraft["checks"];
    issuedCheckIds?: readonly string[];
  };

export type GoalRecordAction =
  | {
      kind: "achieve";
      checks: readonly GoalCheck[];
      checked: readonly string[];
      requestId?: string;
    }
  | { kind: "defer"; reason: string; requestId?: string }
  | { kind: "add-gate"; gate: GoalGate }
  | { kind: "drop" | "release"; reason: string }
  | { kind: "reopen" };

export const GoalTermsOwner = createContext<
  | {
      orgId: string;
      terms: ReadonlyMap<string, SavedGoalTerms>;
      save: (goalId: string, draft: SavedGoalTerms) => void;
      act: (goalId: string, action: GoalRecordAction) => void;
      offer: (goalId: string, id: string) => void;
      offerMembers: readonly { id: string; name: string }[];
    }
  | undefined
>(undefined);

export function goalWithRecordAction(
  goal: GoalListGoal,
  action: GoalRecordAction,
  reader: string,
  readerId?: string,
): GoalListGoal {
  if (
    (readerId ? goal.ownerId !== readerId : goal.owner !== reader) ||
    !goal.mayCheck
  )
    return goal;
  if (action.kind === "reopen") {
    if (!goal.finished) return goal;
    const failed =
      goal.finished !== "Achieved" &&
      goal.checks.some(({ state }) => state === "failed");
    return {
      ...goal,
      finished: undefined,
      finishedOn: undefined,
      deferredReason: undefined,
      agent: undefined,
      request: undefined,
      health: failed ? "Off track" : "On track",
      reason: "Reopened · no agent yet",
      checks:
        goal.finished === "Achieved"
          ? goal.checks.map((check) => ({
              ...check,
              state: "cleared",
              finding: `Passed${check.observedOn ? ` ${check.observedOn}` : ""} · before it was reopened`,
              defaultFinding: undefined,
              summary: "Check again",
              defaultSummary: undefined,
              observedOn: undefined,
              by: undefined,
              badge: undefined,
              canCheck: true,
              history:
                !check.defaultFinding && check.finding
                  ? [...(check.history ?? []), check.finding]
                  : check.history,
              target: check.target && {
                ...check.target,
                readings: check.target.readings.map((reading) => ({
                  ...reading,
                  setsState: false,
                })),
              },
            }))
          : goal.checks.map((check) => ({ ...check, canCheck: true })),
    };
  }
  if (goal.finished) return goal;
  if (action.kind === "add-gate") {
    const next = gateWords(englishTranslator, action.gate);
    if (
      goal.health === "Proposed" ||
      goalGates(goal).some(
        (existing) => gateWords(englishTranslator, existing) === next,
      )
    )
      return goal;
    return { ...goal, addedGates: [...(goal.addedGates ?? []), action.gate] };
  }
  if (action.kind === "achieve") {
    if (
      goal.period ||
      !goal.checks.length ||
      !sameCheckReview(action.checks, goal.checks) ||
      (goal.request?.kind === "confirm" ? goal.request.id : undefined) !==
        action.requestId
    )
      return goal;
    const claimed = goal.checks.filter(({ state }) => state !== "passed");
    if (
      claimed.length !== action.checked.length ||
      claimed.some(
        ({ id, state, proof }) =>
          state !== "claimed" || !proof || !action.checked.includes(id),
      )
    )
      return goal;
    const observedOn = formats("en", "UTC").monthDay(
      new Date(goalNow).toISOString(),
    );
    return {
      ...goal,
      finished: "Achieved",
      finishedOn: "2026-11-25",
      health: undefined,
      reason: `Achieved ${observedOn} · confirmed by ${reader}`,
      request: undefined,
      checks: goal.checks.map((check) =>
        check.state === "passed"
          ? check
          : {
              ...check,
              state: "passed",
              finding: `${reader} checked this · ${observedOn} · ${check.proof?.label ?? ""}`,
              defaultFinding: undefined,
              observedOn,
              by: { kind: "text", text: reader },
              badge: { name: reader },
              summary: observedOn,
              defaultSummary: undefined,
            },
      ),
    };
  }
  const reason = action.reason.trim();
  if (!reason) return goal;
  if (action.kind === "drop")
    return {
      ...goal,
      finished: "Dropped",
      finishedOn: "2026-11-25",
      health: undefined,
      reason,
      request: undefined,
    };
  if (action.kind === "defer")
    return goal.period ||
      (goal.request?.kind === "confirm" ? goal.request.id : undefined) !==
        action.requestId
      ? goal
      : {
          ...goal,
          reason: `Not yet · ${reason}`,
          deferredReason: reason,
          request: goal.request?.kind === "confirm" ? undefined : goal.request,
        };
  return goal.agent
    ? {
        ...goal,
        agent: undefined,
        reason: `Pursuit released · ${reason}`,
        request:
          goal.request?.asker === goal.agent.name ? undefined : goal.request,
      }
    : goal;
}

export function goalRecordChanges(current: GoalListGoal, next: GoalListGoal) {
  return Object.fromEntries(
    (Object.keys(next) as (keyof GoalListGoal)[])
      .filter((key) => next[key] !== current[key])
      .map((key) => [key, next[key]]),
  ) as Partial<GoalListGoal>;
}

export const defaultOrgId = "org-rowanfield";

export function personalOrgId(namespace: string) {
  return `org-personal-${namespace}`;
}

export function goalStateKey(
  goal: Pick<GoalListGoal, "spaceId" | "id" | "orgId">,
  orgId = defaultOrgId,
) {
  return `${goal.orgId ?? orgId}\0${goal.spaceId}\0${goal.id}`;
}

export function collectionKey(spaceId: string, orgId = defaultOrgId) {
  return `${orgId}\0${spaceId}`;
}

export function goalProofWords(check: GoalCheck) {
  if (check.proof) return check.proof.label;
  if (check.proofWords) return check.proofWords;
  if (check.defaultFinding) return "";
  return check.state === "unchecked" ? check.finding : "";
}

export function approvedProposalChecks(
  checks: readonly GoalCheck[],
  terms?: SavedGoalTerms,
  proposal?: RecordedProposal,
): GoalCheck[] {
  return checks.map((check, index) => {
    const proof =
      terms?.checks[index]?.proof ??
      (proposal && proposalCheckProof(proposal, check.id)) ??
      goalProofWords(check);
    return {
      ...check,
      state: "unchecked",
      finding: proof,
      defaultFinding: proof ? undefined : ("not_checked_yet" as const),
      summary: "",
      defaultSummary: true,
      canCheck: true,
    };
  });
}

export function goalEditCheckRecords(
  current: readonly GoalCheck[],
  form: GoalSetupDraft["checks"],
  issued: readonly string[] = [],
) {
  const used = new Set([...issued, ...current.map(({ id }) => id)]);
  let next = 1;
  const checkRecords = form.map((field) => {
    const position = Number(/^C-(\d+)$/u.exec(field.id)?.[1] ?? 0);
    const previous = current[position - 1];
    if (previous) return previous;
    while (used.has(`C-${String(next)}`)) next += 1;
    const id = `C-${String(next)}`;
    used.add(id);
    return { ...field, id };
  });
  return { checkRecords, issuedCheckIds: [...used] };
}

export function editedGoalChecks(
  current: readonly GoalCheck[],
  draft: SavedGoalTerms,
  canCheck: boolean,
  previousTerms?: GoalDraft["checks"],
  proposed = false,
) {
  return draft.checks.map(({ wording, proof }, index) => {
    const terms = draft.checkRecords?.[index];
    const id = terms?.id ?? `C-${String(index + 1)}`;
    const previousIndex = current.findIndex((item) => item.id === id);
    const previous = current[previousIndex];
    if (!previous)
      return {
        ...terms,
        id,
        number: id,
        title: wording,
        state: proposed ? ("proposed" as const) : ("unchecked" as const),
        finding: proposed ? "" : proof,
        defaultFinding:
          proposed || !proof ? ("not_checked_yet" as const) : undefined,
        summary: "",
        defaultSummary: true as const,
        canCheck,
      };
    const target = terms ? terms.target : previous.target;
    const oldTarget = previous.target;
    const decider = terms ? terms.decider : previous.decider;
    if (
      previous.title === wording &&
      (previousTerms?.[previousIndex]?.proof ?? goalProofWords(previous)) ===
        proof &&
      previous.decider === decider &&
      oldTarget?.direction === target?.direction &&
      oldTarget?.unit === target?.unit &&
      oldTarget?.baseline === target?.baseline &&
      oldTarget?.target === target?.target
    )
      return previous;
    const wordingVersion = String(Number(previous.wordingVersion ?? "1") + 1);
    if (proposed) return { ...previous, title: wording, wordingVersion };
    return {
      id,
      number: id,
      title: wording,
      wordingVersion,
      state: "cleared" as const,
      finding: "Its wording changed. Check again against the new wording.",
      summary: "Check again",
      proof: previous.proof?.label === proof ? previous.proof : undefined,
      history:
        !previous.defaultFinding && previous.finding
          ? [...(previous.history ?? []), previous.finding]
          : previous.history,
      decider,
      targetTerms: terms?.targetTerms,
      target: target && {
        ...target,
        name: wording,
        version: (oldTarget?.version ?? 0) + 1,
        readings: (oldTarget?.readings ?? []).map((reading) => ({
          ...reading,
          setsState: false,
        })),
      },
      canCheck: previous.canCheck,
      mayDecide: terms?.mayDecide,
    };
  });
}

export function goalWithTerms(
  goal: GoalListGoal,
  draft: SavedGoalTerms,
  previous?: SavedGoalTerms,
) {
  const proposed = goal.health === "Proposed";
  const proposal = proposed
    ? crewProposals.find(({ key }) => key === goal.key)
    : undefined;
  const previousChecks =
    previous?.checks ??
    (proposal &&
      goal.checks.map(({ title, id }) => ({
        wording: title,
        proof: proposalCheckProof(proposal, id) ?? "",
      })));
  const checks = editedGoalChecks(
    goal.checks,
    draft,
    Boolean(goal.mayCheck && !proposed),
    previousChecks,
    proposed,
  );
  const current: GoalListGoal = {
    ...goal,
    title: draft.title,
    outcome: draft.outcome,
    due: draft.period ? undefined : draft.due,
    period: draft.period,
    constraints: draft.constraints,
    cadence: draft.period ? undefined : draft.cadence,
    gate: draft.gate,
    budget: draft.budget ?? undefined,
    checks,
  };
  const materialEdit =
    current.title !== goal.title ||
    checks.length !== goal.checks.length ||
    checks.some((check, index) => {
      const prior = goal.checks[index];
      return (
        !prior ||
        check.id !== prior.id ||
        check.title !== prior.title ||
        check.state !== prior.state ||
        check.wordingVersion !== prior.wordingVersion ||
        check.proof?.href !== prior.proof?.href
      );
    });
  if (current.request?.kind === "confirm") {
    if (!hasReviewBasis(current)) current.request = undefined;
    else if (materialEdit) {
      const rebuilt = withAchievementRequest(
        current,
        (current.request.confirmation?.revision ?? 0) + 1,
        current.ownerId,
        current.request,
      );
      current.request = rebuilt.request;
      current.reason = rebuilt.reason;
    }
  }
  const base = goal.healthWithoutFailedChecks;
  if (base && !checks.some(({ state }) => state === "failed"))
    return { ...current, ...base };
  return current;
}

export function applyCheckFinding(
  previous: GoalCheck,
  finding: CheckFinding,
  reader: string,
): GoalCheck | undefined {
  const { wordingVersion, verdict, evidenceVerdict, file, note, reading } =
    finding;
  if (
    previous.id !== finding.checkId ||
    (previous.wordingVersion ?? "1") !== wordingVersion
  )
    return;
  const access = checkFindingAccess(previous, reader);
  const proof = [note, file?.name].filter(Boolean).join(" · ");
  if (!proof) return;
  const attachments = file
    ? [...(previous.attachments ?? []), { wordingVersion, file }]
    : previous.attachments;
  if (access === "evidence" && evidenceVerdict && !verdict) {
    const position =
      evidenceVerdict === "passed" ? "says it’s ready" : "says it isn’t ready";
    return {
      ...previous,
      attachments,
      evidence: [
        ...(previous.evidence ?? []),
        `Evidence · ${reader} ${position} · ${proof}`,
      ],
    };
  }
  if (access !== "decide" || !verdict || evidenceVerdict) return;

  const at = new Date(goalNow).toISOString();
  const figure = previous.target;
  if (
    figure &&
    (reading === undefined ||
      !Number.isFinite(reading) ||
      (meetsTarget(reading, figure.direction, figure.target)
        ? "passed"
        : "failed") !== verdict)
  )
    return;
  const readings =
    figure && reading !== undefined && Number.isFinite(reading)
      ? [
          ...figure.readings.map((item) => ({ ...item, setsState: false })),
          {
            at,
            value: reading,
            unit: figure.unit,
            source: reader,
            independent: true,
            setsState: true,
            version: figure.version,
          },
        ]
      : undefined;
  return {
    ...previous,
    state: verdict,
    finding: proof,
    proofWords: goalProofWords(previous) || undefined,
    defaultFinding: undefined,
    attachments,
    target:
      figure && readings
        ? {
            ...figure,
            readings,
            lines: [...readings]
              .reverse()
              .map((reading) =>
                datedReadingWords(englishTranslator, formats("en"), reading),
              ),
          }
        : figure,
    summary: verdict === "passed" ? "Passed" : "Failed",
    defaultSummary: undefined,
    badge: { name: reader },
    by: {
      kind: "action",
      actor: reader,
      action: "Checked",
      date: formats("en", "UTC").monthDay(at),
    },
  };
}

export function goalWithFileTombstones(
  goal: GoalListGoal,
  files: FileRecords,
): GoalListGoal {
  const versions = Object.values(files).flatMap((file) =>
    file &&
    (file.goal?.id ? file.goal.id === goal.id : file.goal?.href === goal.href)
      ? file.versions.flatMap((copy) =>
          copy.deleted
            ? [
                {
                  ids: copy.checkIds,
                  text: `${file.filename} · File v${String(copy.number)} · ${tombstoneWords(copy.deleted)}`,
                },
              ]
            : [],
        )
      : [],
  );
  if (!versions.length) return goal;
  return {
    ...goal,
    checks: goal.checks.map((check) => ({
      ...check,
      evidence: Array.from(
        new Set([
          ...(check.evidence ?? []),
          ...versions
            .filter(({ ids }) => ids?.includes(check.id))
            .map(({ text }) => text),
        ]),
      ),
    })),
  };
}

export function goalWithCheck(
  goal: GoalListGoal,
  updated: GoalCheck,
): GoalListGoal {
  const previous = goal.checks.find(({ id }) => id === updated.id);
  if (
    !previous ||
    (previous.wordingVersion ?? "1") !== (updated.wordingVersion ?? "1")
  )
    return goal;
  const checks = goal.checks.map((check) =>
    check.id === updated.id
      ? {
          ...check,
          ...updated,
          canCheck: check.canCheck,
          mayDecide: check.mayDecide,
        }
      : check,
  );
  const current: GoalListGoal = {
    ...goal,
    checks,
    ...(updated.state === "passed" && updated.by !== previous.by
      ? { deferredReason: undefined }
      : {}),
  };
  const materialEdit =
    current.title !== goal.title ||
    checks.length !== goal.checks.length ||
    checks.some((check, index) => {
      const prior = goal.checks[index];
      return (
        !prior ||
        check.id !== prior.id ||
        check.title !== prior.title ||
        check.state !== prior.state ||
        check.wordingVersion !== prior.wordingVersion ||
        check.proof?.href !== prior.proof?.href
      );
    });
  if (current.request?.kind === "confirm") {
    if (!hasReviewBasis(current)) current.request = undefined;
    else if (materialEdit) {
      const rebuilt = withAchievementRequest(
        current,
        (current.request.confirmation?.revision ?? 0) + 1,
        current.ownerId,
        current.request,
      );
      current.request = rebuilt.request;
      current.reason = rebuilt.reason;
    }
  }
  if (
    previous.state === updated.state ||
    goal.finished ||
    goal.health === "Proposed"
  )
    return current;
  const base = goal.healthWithoutFailedChecks ?? {
    health: goal.health,
    reason: goal.reason,
  };
  const failed = checks.find(({ state }) => state === "failed");
  const health =
    failed && base.health !== "Off track"
      ? { health: "Off track" as const, reason: `${failed.id} failed · Nov 25` }
      : base;
  return { ...current, ...health, healthWithoutFailedChecks: base };
}

export type FailedGoalCheck = { goal: string; at: string; title: string };

function failedCheckObservation(
  goal: string,
  check: GoalCheck,
  previous?: GoalCheck,
): FailedGoalCheck[] {
  return check.state === "failed" &&
    check.by?.kind === "action" &&
    check.by.action === "Checked" &&
    check.by !== previous?.by
    ? [{ goal, title: check.title, at: new Date(goalNow).toISOString() }]
    : [];
}

export function createsAchievementRequest(
  before: GoalListGoal,
  after: GoalListGoal,
  updated: GoalCheck,
) {
  return (
    before !== after &&
    updated.state === "passed" &&
    updated.by !== before.checks.find(({ id }) => id === updated.id)?.by &&
    !after.finished &&
    !after.period &&
    after.health !== "Proposed" &&
    (!after.request || after.request.kind === "confirm") &&
    hasReviewBasis(after)
  );
}

export function withAchievementRequest(
  after: GoalListGoal,
  ticket: number,
  readerId: string,
  previousRequest?: GoalListRequest,
  updatedCheckId?: string,
) {
  const claimed = after.checks.filter(
    ({ state }) => state === "claimed",
  ).length;
  const passed = after.checks.filter(({ state }) => state === "passed").length;
  const total = after.checks.length;
  const previousPreview =
    previousRequest?.kind === "confirm"
      ? previousRequest.confirmation?.preview
      : undefined;
  const revision = Math.max(ticket, (previousPreview?.revision ?? 0) + 1);
  const checkSource = (check: GoalCheck): string =>
    check.by?.kind === "action"
      ? check.by.actor
      : check.by?.kind === "agent"
        ? check.by.name
        : (check.by?.kind === "text" || check.by?.kind === "channel") &&
            typeof check.by.text === "string"
          ? check.by.text
          : (check.badge?.name ?? after.agent?.name ?? after.owner);
  const preview = {
    revision,
    checks: after.checks.map((check) => {
      const previousRow = previousPreview?.checks.find(
        ({ key }) => key === check.id,
      );
      if (
        previousRow &&
        updatedCheckId &&
        check.id !== updatedCheckId &&
        (previousRow.state === "claimed_pass"
          ? check.state === "claimed" && Boolean(check.proof)
          : check.state === "passed")
      )
        return previousRow;
      const wording = {
        parts: [
          {
            quoted: check.title,
            by: { id: after.ownerId, name: after.owner },
          },
        ],
      };
      if (check.state === "claimed" && check.proof)
        return {
          key: check.id,
          wording,
          state: "claimed_pass" as const,
          state_line: check.summary || `${checkSource(check)} says it passes`,
          source: checkSource(check),
          evidence: [
            {
              label: check.proof.label,
              url: check.proof.href,
              attached: null,
            },
          ],
        };
      const isFreshCheck =
        check.id === updatedCheckId &&
        check.by?.kind === "action" &&
        check.by.action === "Checked";
      return {
        key: check.id,
        wording,
        state: "passed" as const,
        state_line: check.summary || `${checkSource(check)} checked this`,
        source: checkSource(check),
        evidence: check.finding
          ? [
              {
                label: check.finding,
                url: isFreshCheck ? null : (check.proof?.href ?? null),
                attached: null,
              },
            ]
          : [],
      };
    }),
    effects: previousPreview?.effects ?? [],
    spend: previousPreview?.spend.length
      ? previousPreview.spend
      : after.budget != null
        ? [
            `Final spend: $${String(after.spend ?? 0)} of $${String(after.budget)}`,
          ]
        : [],
  };
  const request: GoalListRequest = {
    id: `${after.key}-achievement-${String(ticket)}`,
    recordId: `${after.id}-achievement-${String(ticket)}`,
    spaceId: after.spaceId,
    goalKey: after.key,
    goalId: after.id,
    kind: "confirm",
    asker: after.agent?.name ?? after.owner,
    askerId: after.agent?.id ?? after.ownerId,
    decider: after.owner,
    deciderId: after.ownerId,
    mayDecide: after.ownerId === readerId,
    question: `Can you confirm ${after.title} is achieved?`,
    minutes: 0,
    age: "now",
    confirmation: { revision, preview },
  };
  const actionLine =
    after.ownerId === readerId
      ? "confirm it’s achieved"
      : `waiting for ${after.owner} to confirm`;
  const reason =
    claimed > 0
      ? `${String(passed)} of ${String(total)} checks pass · ${String(claimed)} to review · ${actionLine}`
      : `All ${String(total)} checks pass · ${actionLine}`;
  return {
    deferredReason: undefined,
    request,
    reason,
  };
}

export function confirmationStatusWords(
  goal: Pick<GoalListGoal, "checks" | "owner" | "request">,
  readerId?: string,
) {
  if (goal.request?.kind !== "confirm") return undefined;
  const claimed = goal.checks.filter(({ state }) => state === "claimed").length;
  const passed = goal.checks.filter(({ state }) => state === "passed").length;
  const total = goal.checks.length;
  const actionLine =
    readerId && goal.request.deciderId === readerId
      ? "confirm it’s achieved"
      : `waiting for ${goal.request.decider} to confirm`;
  return claimed > 0
    ? `${String(passed)} of ${String(total)} checks pass · ${String(claimed)} to review · ${actionLine}`
    : `All ${String(total)} checks pass · ${actionLine}`;
}

export function goalForReader(
  goal: GoalListGoal,
  readerId?: string,
): GoalListGoal {
  if (goal.request?.kind !== "confirm" || !readerId) return goal;
  const mayDecide = Boolean(
    goal.mayCheck &&
    goal.request.deciderId &&
    goal.request.deciderId === readerId,
  );
  const reason = confirmationStatusWords(goal, readerId) ?? goal.reason;
  if (goal.request.mayDecide === mayDecide && goal.reason === reason)
    return goal;
  return {
    ...goal,
    reason,
    request: { ...goal.request, mayDecide },
  };
}

export function useLinkedGoalFindings(orgId = defaultOrgId) {
  type Changes = {
    findings?: Readonly<Record<string, GoalCheck>>;
    fields?: Partial<GoalListGoal>;
    snapshot?: GoalListGoal;
    terms?: SavedGoalTerms;
    failedChecks?: readonly FailedGoalCheck[];
  };
  type GoalCollection = {
    goals: GoalListGoal[];
    terms: ReadonlyMap<string, SavedGoalTerms>;
    nextAchievement: number;
    nextCreatedGoal: number;
  };
  const [saved, setSaved] = useState<Partial<Record<string, Changes>>>({});
  const [collections, setCollections] = useState<
    Partial<
      Record<string, GoalCollection & { initialGoals: readonly GoalListGoal[] }>
    >
  >({});
  const currentSaved = useRef(saved);
  const currentCollections = useRef(collections);
  const nextAchievement = useRef(1);

  function writeSaved(update: (previous: typeof saved) => typeof saved) {
    const next = update(currentSaved.current);
    currentSaved.current = next;
    setSaved(next);
  }
  function writeCollections(
    update: (previous: typeof collections) => typeof collections,
  ) {
    const next = update(currentCollections.current);
    currentCollections.current = next;
    setCollections(next);
  }

  function read(goal: GoalListGoal, changes?: Changes) {
    return changes
      ? Object.values(changes.findings ?? {}).reduce(goalWithCheck, {
          ...goal,
          ...changes.fields,
        })
      : goal;
  }
  function write(
    goal: GoalListGoal,
    update: (current: GoalListGoal, terms?: SavedGoalTerms) => GoalListGoal,
    terms?: SavedGoalTerms,
  ) {
    const key = goalStateKey(goal, orgId);
    writeSaved((previous) => {
      const existing = previous[key];
      const current = read(goal, existing);
      const next = update(current, existing?.terms);
      if (next === current) return previous;
      const fields = goalRecordChanges(current, next);
      const bakedDeferral = Boolean(
        next.deferredReason &&
        (next.deferredReason !== current.deferredReason ||
          next.reason !== current.reason ||
          next.request !== current.request),
      );
      const failures = next.checks.flatMap((check) =>
        failedCheckObservation(
          goal.key,
          check,
          current.checks.find(({ id }) => id === check.id),
        ),
      );
      return {
        ...previous,
        [key]: {
          ...existing,
          fields: {
            ...existing?.fields,
            ...fields,
            ...(bakedDeferral
              ? {
                  checks: next.checks,
                  health: next.health,
                  healthWithoutFailedChecks: next.healthWithoutFailedChecks,
                  deferredReason: next.deferredReason,
                  reason: next.reason,
                  request: next.request,
                }
              : {}),
          },
          snapshot: next,
          findings:
            bakedDeferral || next.checks !== current.checks
              ? undefined
              : existing?.findings,
          terms: terms ?? existing?.terms,
          failedChecks: failures.length
            ? [...(existing?.failedChecks ?? []), ...failures]
            : existing?.failedChecks,
        },
      };
    });
  }
  function allocateAchievementTicket(min = 1) {
    const ticket = Math.max(nextAchievement.current, min);
    nextAchievement.current = ticket + 1;
    return ticket;
  }
  const terms = new Map(
    Object.entries(saved).flatMap(([key, changes]) =>
      changes?.terms ? [[key, changes.terms] as const] : [],
    ),
  );
  return {
    orgId,
    allocateAchievementTicket,
    change: write,
    terms,
    failedChecks(spaceId: string) {
      const prefix = `${collectionKey(spaceId, orgId)}\0`;
      return Object.entries(saved).flatMap(([key, changes]) =>
        key.startsWith(prefix) ? (changes?.failedChecks ?? []) : [],
      );
    },
    savedGoals(spaceId: string) {
      const prefix = `${collectionKey(spaceId, orgId)}\0`;
      return Object.entries(saved).flatMap(([key, changes]) =>
        key.startsWith(prefix) && changes?.snapshot ? [changes.snapshot] : [],
      );
    },
    readCurrent(goal: GoalListGoal | undefined, spaceId: string, key: string) {
      const current =
        currentCollections.current[collectionKey(spaceId, orgId)]?.goals.find(
          (item) => item.key === key,
        ) ?? goal;
      return (
        current &&
        read(current, currentSaved.current[goalStateKey(current, orgId)])
      );
    },
    collection(spaceId: string) {
      return collections[collectionKey(spaceId, orgId)];
    },
    changeCollection(
      spaceId: string,
      initial: GoalCollection,
      change: (current: GoalCollection) => GoalCollection,
    ) {
      const key = collectionKey(spaceId, orgId);
      writeCollections((current) => ({
        ...current,
        [key]: {
          ...change(current[key] ?? initial),
          initialGoals: current[key]?.initialGoals ?? initial.goals,
        },
      }));
    },
    read(goal: GoalListGoal | undefined) {
      return goal && read(goal, saved[goalStateKey(goal, orgId)]);
    },
    taskWithGoalTitle(
      task: Task,
      resolveGoal: (href: string) => GoalListGoal | undefined,
    ) {
      const scope = task.href?.match(/^(.+)\/tasks\/[^/?#]+$/u)?.[1];
      if (!scope || !task.goal) return task;
      const href = `${scope}/goals/${task.goal}`;
      const goal = resolveGoal(href);
      if (goal?.href !== href) return task;
      const { title } = read(goal, saved[goalStateKey(goal, orgId)]);
      return title === task.goalLabel ? task : { ...task, goalLabel: title };
    },
    save(goal: GoalListGoal, check: GoalCheck, readerId: string) {
      const stateKey = goalStateKey(goal, orgId);
      const currentExisting = currentSaved.current[stateKey];
      const currentBefore = read(goal, currentExisting);
      const currentAfter = goalWithCheck(currentBefore, check);
      const ticket = createsAchievementRequest(
        currentBefore,
        currentAfter,
        check,
      )
        ? allocateAchievementTicket()
        : undefined;
      writeSaved((previous) => {
        const existing = previous[stateKey];
        const before = read(goal, existing);
        const after = goalWithCheck(before, check);
        if (after === before) return previous;
        const prior =
          existing?.findings?.[check.id] ??
          existing?.fields?.checks?.find(({ id }) => id === check.id) ??
          before.checks.find(({ id }) => id === check.id);
        const failures = failedCheckObservation(goal.key, check, prior);
        const creates =
          ticket !== undefined &&
          createsAchievementRequest(before, after, check);
        const keepsRequestField =
          creates ||
          after.request !== before.request ||
          (after.request !== undefined && after.request.kind !== "approval");
        const fieldUpdates: Partial<GoalListGoal> = {
          checks: after.checks,
          health: after.health,
          healthWithoutFailedChecks: after.healthWithoutFailedChecks,
          reason: after.reason,
          deferredReason: after.deferredReason,
          ...(keepsRequestField ? { request: after.request } : {}),
          ...(creates
            ? withAchievementRequest(
                after,
                ticket,
                readerId,
                before.request,
                check.id,
              )
            : {}),
        };
        return {
          ...previous,
          [stateKey]: {
            ...existing,
            fields: { ...existing?.fields, ...fieldUpdates },
            snapshot: { ...after, ...fieldUpdates },
            findings: undefined,
            failedChecks: failures.length
              ? [...(existing?.failedChecks ?? []), ...failures]
              : existing?.failedChecks,
          },
        };
      });
    },
    owner(
      goal: GoalListGoal,
      reader: string,
      writable: boolean,
      offer: (id: string) => void,
      settle: (before: GoalListGoal, after: GoalListGoal) => void,
      offerMembers: readonly { id: string; name: string }[],
      readerId?: string,
    ) {
      return {
        orgId,
        terms,
        offerMembers,
        save(goalId: string, draft: SavedGoalTerms) {
          if (goalId !== goal.id || !writable) return;
          write(
            goal,
            (current, previous) =>
              (readerId
                ? current.ownerId === readerId
                : current.owner === reader) &&
              current.mayCheck &&
              !current.finished
                ? goalWithTerms(current, draft, previous)
                : current,
            draft,
          );
        },
        act(goalId: string, action: GoalRecordAction) {
          if (goalId === goal.id && writable) {
            settle(goal, goalWithRecordAction(goal, action, reader, readerId));
            write(goal, (current) =>
              goalWithRecordAction(current, action, reader, readerId),
            );
          }
        },
        offer(goalId: string, id: string) {
          if (goalId === goal.id && writable) offer(id);
        },
      };
    },
  };
}
