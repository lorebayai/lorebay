import { requests } from "./inbox";
import {
  deletedCopyPreview,
  files,
  filesResultTask,
  resultThumbnail,
} from "./space-files-data";
import { goalAfterMemberChange } from "./space-access";
import { addressedGoal } from "./space-goals";
import {
  membersOf,
  savedSpaceRequest,
  spaceTaskAt,
  type StorySession,
} from "./space-story-route";
import {
  cardChanges,
  crewAddress,
  type Change,
  type StreamCard,
} from "./spaces-shared";

function linkedRecord(href?: string) {
  return href ? new URL(href, "https://lorebay.example.com") : undefined;
}

export function streamRequestId(card: StreamCard) {
  return cardChanges(card)
    .map((change) => linkedRecord(change.href)?.searchParams.get("request"))
    .find(Boolean);
}

export function projectSpaceStream(
  card: StreamCard,
  session: StorySession,
  reader: string,
): StreamCard {
  const { state } = membersOf(session, card.space);
  const history = state?.results;
  const localVersions =
    card.space === "crew" ? session.catalog?.versions : undefined;
  const catalog =
    localVersions && Object.values(localVersions).map(({ record }) => record);
  const address = linkedRecord(card.href);
  const sourceGoal = addressedGoal(
    address?.pathname ?? card.href,

    true,
    reader,
  );
  const goal =
    sourceGoal &&
    goalAfterMemberChange(
      session.goals.read(sourceGoal) ?? sourceGoal,
      state,
      reader,
    );
  const result = (href?: string, submitted?: number) => {
    const task = linkedRecord(href);
    if (!task) return undefined;
    const versions = history?.[task.pathname];
    if (!versions) return undefined;
    const addressed = task.searchParams.get("v");
    const version =
      submitted ??
      (addressed
        ? Number(addressed)
        : spaceTaskAt(
            task.pathname,
            { name: reader, role: "Viewer", writable: false },
            catalog,
          )?.task.version);
    return version === undefined ? undefined : versions[version]?.decision;
  };
  const status = {
    accepted: "Accepted",
    changes: "Returned",
    declined: "Declined",
  } as const;
  const decision = result(card.href);
  const requestId = streamRequestId(card);
  const currentRequest = requestId
    ? requests.find(({ id }) => id === requestId)
    : undefined;
  const answer = currentRequest && savedSpaceRequest(session, currentRequest);
  function change(item: Change): Change {
    const id = linkedRecord(item.href)?.searchParams.get("request");
    const request = id && requests.find((entry) => entry.id === id);
    const answer = request && savedSpaceRequest(session, request);
    const reviewed = item.kind === "Results" && result(item.href);
    return answer && item.status === "Waiting on you"
      ? {
          ...item,
          status: answer.verb === "Withdrawn" ? "Withdrawn" : "Answered",
        }
      : reviewed
        ? { ...item, status: status[reviewed.verdict] }
        : item;
  }
  return {
    ...card,
    ...(goal &&
      goal !== sourceGoal && {
        title: goal.title,
        status: goal.finished ?? goal.health,
        reason: goal.reason,
        checks: goal.checks.map(({ state }) => state),
      }),
    ...(decision && {
      status: status[decision.verdict],
      reason: decision.reason ?? card.reason,
    }),
    ...(answer &&
      card.key?.startsWith("T-") && {
        status: answer.verb === "Withdrawn" ? "Withdrawn" : "Answered",
        summary:
          answer.verb === "Withdrawn"
            ? answer.answer
            : "Answered · " + answer.answer,
      }),
    ...(decision && {
      summary:
        status[decision.verdict] +
        (decision.reason ? " · " + decision.reason : ""),
    }),
    changes: card.changes.map(change),
    folded: card.folded && { changes: card.folded.changes.map(change) },
    reading: card.reading && {
      ...card.reading,
      changes: card.reading.changes.map(change),
    },
    covers: card.covers?.flatMap((file) => {
      if (card.space !== "crew") return [file];
      const stored = localVersions?.[file.id];
      const source = stored?.record ?? files.find(({ id }) => id === file.id);
      const copy = stored?.versions.find(
        ({ number }) => number === file.version,
      );
      if (stored && !copy) return [];
      const submitted = copy
        ? copy.result
        : source &&
            file.version === (source.submittedVersion ?? source.version) &&
            source.role !== "supporting"
          ? filesResultTask(source.task, catalog)?.version
          : undefined;
      const verdict =
        source && submitted !== undefined
          ? result(crewAddress + "/tasks/" + source.task, submitted)
          : undefined;
      const mark = copy?.deleted
        ? "Deleted"
        : verdict && status[verdict.verdict];
      return [
        {
          ...file,
          title: source?.title ?? file.title,
          preview:
            deletedCopyPreview(source?.filename ?? "", copy) ??
            copy?.preview ??
            resultThumbnail(file),
          detail: mark
            ? "Version " + String(file.version) + " · " + mark
            : file.detail,
        },
      ];
    }),
  };
}
