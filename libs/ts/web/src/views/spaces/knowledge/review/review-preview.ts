import { levelsAt, type Entry, type Folder } from "../library/model";
import {
  decisionFor,
  type Decision,
  type Decisions,
  type ReviewChange,
  type ReviewProposal,
} from "./review-model";

type Approved = { change: ReviewChange; decision: Decision };

function applyApproved(entry: Entry, { change, decision }: Approved): Entry {
  const body =
    change.body === undefined ? entry.body : (decision.after ?? change.body);
  const destination =
    change.kind === "move"
      ? (decision.destinationPath ?? change.destinationPath)
      : undefined;
  return {
    ...entry,
    name: decision.name ?? change.name ?? entry.name,
    body,
    ...(change.summary ? { summary: change.summary } : {}),
    ...(change.kind === "rule" ? { rule: true } : {}),
    ...(change.kind === "new" ? { proposed: false } : {}),
    ...(destination ? { canonicalPath: destination } : {}),
  };
}

function withEntry(
  folder: Folder,
  path: readonly string[],
  entry: Entry,
): Folder {
  const [head, ...rest] = path;
  if (head === undefined) {
    return { ...folder, entries: [...folder.entries, entry] };
  }
  return {
    ...folder,
    folders: folder.folders.map((child) =>
      child.id === head ? withEntry(child, rest, entry) : child,
    ),
  };
}

/** The library as it reads once the proposal's approved changes are applied; the live library stays untouched. */
export function previewLibrary(
  root: Folder,
  proposal: ReviewProposal,
  decisions: Decisions,
): Folder {
  const approved = proposal.changes.flatMap((change): Approved[] => {
    const decision = decisionFor(change, decisions);
    return !change.stale && decision?.kind === "approved"
      ? [{ change, decision }]
      : [];
  });
  if (approved.length === 0) return root;
  const present = new Set<string>();
  const visit = (folder: Folder): Folder => ({
    ...folder,
    entries: folder.entries.map((entry) => {
      present.add(entry.id);
      return approved
        .filter(({ change }) => change.entryId === entry.id)
        .reduce(applyApproved, entry);
    }),
    folders: folder.folders.map(visit),
  });
  const projected = visit(root);
  return approved
    .filter(
      ({ change }) => change.kind === "new" && !present.has(change.entryId),
    )
    .reduce((library, item) => {
      const { change, decision } = item;
      const levels = levelsAt(library, change.folderPath ?? []);
      const path = levels.slice(1).map(({ id }) => id);
      const entry: Entry = applyApproved(
        {
          id: change.entryId,
          name: change.title,
          summary: "",
          body: "",
          canonicalPath: path,
          dailyReads: [],
        },
        { change: { ...change, kind: "new" }, decision },
      );
      return withEntry(library, path, entry);
    }, projected);
}
