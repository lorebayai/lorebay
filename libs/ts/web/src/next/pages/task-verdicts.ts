import type {
  TaskDetail,
  TaskResultVersion,
  TaskVerdictResponse,
  VerdictTaskResult,
} from "../../api/tasks";

export type VerdictConflict =
  | {
      kind: "version_changed";
      fromVersion: number;
      message: string;
      direct?: boolean;
    }
  | {
      kind: "already_decided";
      fromVersion: number;
      message: string;
      knownWithdrawn: ReadonlySet<string>;
      direct?: boolean;
    };

type VerdictReads = {
  history?: readonly TaskResultVersion[];
  cached?: readonly TaskResultVersion[];
  remembered?: ReadonlyMap<string, TaskVerdictResponse>;
  saved?: VerdictTaskResult;
  takenBack?: ReadonlyMap<string, { version: number }>;
  conflict?: VerdictConflict;
  version?: number;
  takeBackReader?: string;
};

export function resolveTaskVerdicts(
  task: TaskDetail,
  {
    history = [],
    cached = history,
    remembered,
    saved,
    takenBack,
    conflict,
    version = task.result_version,
    takeBackReader,
  }: VerdictReads = {},
) {
  const latest = task.result_version;
  const read = [...cached.flatMap((row) => row.verdicts), ...task.verdicts];
  const receipt = saved?.task_id === task.task_id ? saved : undefined;
  const readSaved =
    receipt &&
    (remembered?.has(receipt.verdict.id) ||
      read.some(({ id }) => id === receipt.verdict.id));
  // A withdrawal is permanent, even when a task response was already in flight.
  const marks = new Map(remembered);
  for (const verdict of [...read, ...(receipt ? [receipt.verdict] : [])]) {
    if (verdict.voided_by) marks.set(verdict.id, verdict);
  }
  const pending =
    receipt &&
    !readSaved &&
    task.state === "done" &&
    receipt.version === latest &&
    receipt.review_revision > (task.review_revision ?? -1)
      ? receipt
      : undefined;
  const byId = new Map(
    [
      ...(pending ? [pending.verdict] : []),
      ...history.flatMap((row) => row.verdicts),
      ...task.verdicts,
      ...marks.values(),
    ].map((verdict) => [verdict.id, verdict]),
  );
  const withdrawn = new Set([...marks.keys(), ...(takenBack?.keys() ?? [])]);
  const verdicts = [...byId.values()].sort(
    (a, b) => b.version - a.version || b.sequence - a.sequence,
  );
  const pendingEarlierTakeBack = [...(takenBack ?? [])].some(
    ([id, { version }]) => version < latest && !marks.has(id),
  );
  // An unreviewed version's summary can name an earlier accepted version.
  const earlierAcceptanceWithdrawn = [...marks.values()].some(
    ({ version, verdict }) => version < latest && verdict === "accepted",
  );
  const rows = new Map(history.map((row) => [row.version, row]));
  const staleStanding = verdicts.find(
    ({ id, version, sequence }) =>
      version === latest &&
      sequence === task.review_revision &&
      withdrawn.has(id),
  );
  const versions = new Map(
    [...new Set([latest, ...rows.keys()])].map((number) => {
      // The live outline can update its review summary before the verdict records arrive.
      const summary =
        number === latest && !rows.has(number) && !pending && !staleStanding
          ? task
          : undefined;
      const standing = verdicts.find(
        ({ version, id, sequence }) =>
          version === number &&
          !withdrawn.has(id) &&
          (!summary || sequence === summary.review_revision),
      );
      const state = standing?.verdict ?? summary?.review ?? "unreviewed";
      const revision = standing?.sequence ?? summary?.review_revision ?? 0;
      const sources =
        number === latest
          ? [pending, rows.get(number), task]
          : [rows.get(number)];
      const words =
        state === "unreviewed" &&
        number === latest &&
        (pendingEarlierTakeBack || earlierAcceptanceWithdrawn)
          ? undefined
          : sources.find(
              (source) =>
                source?.review === state && source.review_revision === revision,
            )?.review_words;
      return [number, { standing, state, revision, words }] as const;
    }),
  );
  const current = versions.get(latest);
  const standing = versions.get(version)?.standing;
  const dismissedConflict =
    conflict?.kind === "already_decided" &&
    verdicts.some(
      ({ id, version }) =>
        version === conflict.fromVersion &&
        withdrawn.has(id) &&
        !conflict.knownWithdrawn.has(id),
    );

  return {
    task:
      task.state === "done" && current
        ? {
            ...task,
            review: current.state,
            review_revision: staleStanding ? null : current.revision,
            review_words: current.words ?? null,
            review_reason: current.standing
              ? current.standing.reason
              : task.review === current.state
                ? task.review_reason
                : null,
            return_tag: current.standing?.tag ?? null,
            review_request:
              current.state === "unreviewed" ? task.review_request : null,
          }
        : task,
    versions,
    standing,
    earlier: verdicts.filter(
      ({ id, version: verdictVersion }) =>
        id !== standing?.id &&
        verdictVersion <= (version || latest) &&
        (!withdrawn.has(id) || marks.has(id)),
    ),
    targets: takeBackReader
      ? verdicts.filter(
          ({ id, by, not_me }) =>
            by.id === takeBackReader &&
            !withdrawn.has(id) &&
            not_me?.state === "available" &&
            not_me.decision === id &&
            (not_me.operation === "not_me_request" ||
              not_me.task.task_id === task.task_id),
        )
      : [],
    marks,
    withdrawn,
    dismissedConflict,
    conflict:
      !dismissedConflict &&
      conflict &&
      (conflict.fromVersion === version || Boolean(conflict.direct))
        ? conflict
        : undefined,
    readSaved,
    refreshFor:
      staleStanding && marks.has(staleStanding.id)
        ? staleStanding.id
        : undefined,
  };
}

export type ResolvedTaskVerdicts = ReturnType<typeof resolveTaskVerdicts>;
export type ResolvedReview = NonNullable<
  ReturnType<ResolvedTaskVerdicts["versions"]["get"]>
>;
