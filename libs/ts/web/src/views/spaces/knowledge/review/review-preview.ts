import {
  deriveFolderName,
  folderHue,
  syntheticRulesFolderId,
  type Entry,
  type Folder,
} from "../library/model";
import {
  decisionFor,
  type Decision,
  type Decisions,
  type ReviewChange,
  type ReviewProposal,
} from "./review-model";

type Approved = { change: ReviewChange; decision: Decision };

const movesEntry = (change: ReviewChange) =>
  change.kind === "move" || change.destinationPath !== undefined;

function applyApproved(
  entry: Entry,
  { change, decision }: Approved,
  loadedBodies: ReadonlyMap<string, string>,
): Entry {
  const body =
    change.body === undefined
      ? entry.body || (loadedBodies.get(entry.id) ?? "")
      : (decision.after ?? change.body);
  const destination = movesEntry(change)
    ? (decision.destinationPath ?? change.destinationPath)
    : undefined;
  // Approving a change with content to a removed entry restores it.
  const restores = change.kind !== "remove" && change.body !== undefined;
  const restored: Entry = { ...entry };
  if (restores) delete restored.removed;
  return {
    ...restored,
    name: decision.name ?? change.name ?? entry.name,
    body,
    ...(change.summary !== undefined ? { summary: change.summary } : {}),
    ...(change.rule !== undefined
      ? { rule: change.rule }
      : change.kind === "rule"
        ? { rule: true }
        : {}),
    ...(change.kind === "new" ? { proposed: false } : {}),
    ...(destination ? { canonicalPath: destination } : {}),
    ...(change.destinationSlug ? { slug: change.destinationSlug } : {}),
  };
}

function withFolderPath(
  folder: Folder,
  segments: readonly string[],
): { folder: Folder; path: string[] } {
  const [head, ...rest] = segments;
  if (!head) return { folder, path: [] };
  const lower = head.toLowerCase();
  const existing = folder.folders.find(
    (child) => child.id === head || child.id.toLowerCase() === lower,
  );
  const child = existing ?? {
    id: head,
    slug: head,
    name: deriveFolderName(head),
    hue: folderHue(head),
    entries: [],
    folders: [],
  };
  const next = withFolderPath(child, rest);
  const folders = existing
    ? folder.folders.map((item) => (item === existing ? next.folder : item))
    : [...folder.folders, next.folder];
  return {
    folder: { ...folder, folders },
    path: [child.id, ...next.path],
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
  loadedBodies: ReadonlyMap<string, string> = new Map(),
): Folder {
  const approved = proposal.changes.flatMap((change): Approved[] => {
    const decision = decisionFor(change, decisions);
    return !change.stale && !change.withdrawn && decision?.kind === "approved"
      ? [{ change, decision }]
      : [];
  });
  if (approved.length === 0) return root;

  const destinationPaths = new Map<string, string[]>();
  let prepared = root;
  for (const { change, decision } of approved) {
    const target =
      change.kind === "new"
        ? (change.folderPath ?? [])
        : movesEntry(change)
          ? (decision.destinationPath ?? change.destinationPath)
          : undefined;
    if (!target) continue;
    const ensured = withFolderPath(prepared, target);
    prepared = ensured.folder;
    destinationPaths.set(change.id, ensured.path);
  }

  const present = new Set<string>();
  const moved: { entry: Entry; path: string[] }[] = [];
  const visit = (folder: Folder, inRulesView: boolean): Folder => {
    const nextEntries: Entry[] = [];
    for (const entry of folder.entries) {
      present.add(entry.id);
      const matching = approved.filter(
        ({ change }) => change.entryId === entry.id,
      );
      if (matching.length === 0) {
        nextEntries.push(entry);
        continue;
      }
      // Approval carries the entry as its hash took it, which the library may have left.
      const base = matching.find(({ change }) => change.base)?.change.base;
      let updated = matching.reduce(
        (current, item) => applyApproved(current, item, loadedBodies),
        { ...entry, ...base },
      );
      let movePath: string[] | undefined;
      for (const { change } of matching) {
        if (movesEntry(change)) {
          movePath = destinationPaths.get(change.id);
        }
      }
      if (movePath) {
        updated = { ...updated, canonicalPath: movePath };
        if (!inRulesView) {
          moved.push({ entry: updated, path: movePath });
          continue;
        }
      }
      nextEntries.push(updated);
    }
    return {
      ...folder,
      entries: nextEntries,
      folders: folder.folders.map((child) =>
        visit(child, inRulesView || child.id === syntheticRulesFolderId),
      ),
    };
  };

  let library = visit(prepared, false);
  for (const item of moved) {
    library = withEntry(library, item.path, item.entry);
  }

  return approved
    .filter(
      ({ change }) => change.kind === "new" && !present.has(change.entryId),
    )
    .reduce((current, item) => {
      const { change, decision } = item;
      const path = destinationPaths.get(change.id) ?? [];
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
        loadedBodies,
      );
      return withEntry(current, path, entry);
    }, library);
}
