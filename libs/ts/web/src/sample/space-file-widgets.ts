import type { CheckPipState } from "@lorebay/ui/check-pips";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import type {
  AcceptedResult,
  FileDraft,
  GoalCheck,
  GoalRow,
  KindCount,
  LargestFile,
  LargestKept,
  RecentFile,
  SinceLooked,
} from "../views/spaces/files/files-page/further-widgets";
import { trimProtection, type Catalog } from "./space-file-catalog";
import {
  goals,
  spaceFileThumbnail,
  taskOf,
  type LibraryFile,
  type SpaceFilePins,
} from "./space-files-data";
import { spaceActor } from "./spaces-shared";

function ageLabel(minutes: number) {
  if (minutes >= 1440) {
    const days = Math.floor(minutes / 1440);
    return `${String(days)} d ago`;
  }
  if (minutes >= 60) {
    const hours = Math.floor(minutes / 60);
    return `${String(hours)} h ago`;
  }
  return `${String(Math.max(1, minutes))} min ago`;
}

function dayLabel(days: number) {
  return days === 0 ? "Today" : `${String(days)} d ago`;
}

export function fileDrafts(files: readonly LibraryFile[]): FileDraft[] {
  return files
    .filter((file) => file.draft)
    .map((file) => {
      const task = taskOf(file);
      const actor = spaceActor(task.agent);
      const preview = spaceFileThumbnail(file);
      const minutes = file.draftMinutes ?? 4;
      return {
        id: file.id,
        title: file.title,
        preview:
          preview.kind === "cover"
            ? { ...preview, file: { ...preview.file, draft: true } }
            : preview,
        version: file.version,
        minutes,
        age: ageLabel(minutes),
        agent: actor.kind === "agent" ? actor.agent : { name: task.agent },
        goal: goals[task.goal] ?? task.goal,
        chapter: file.draftChapter,
      };
    });
}

export function largestFiles(
  catalog: Catalog,
  pins: SpaceFilePins,
): LargestFile[] {
  return Object.values(catalog.versions).flatMap((item) => {
    const copies = item.versions.filter(({ deleted }) => !deleted);
    if (!copies.length) return [];
    const bytes = copies.reduce((total, copy) => total + copy.bytes, 0);
    if (bytes <= 0) return [];
    const pinned = pins[item.record.id]?.version;
    let hasCheck = false;
    let hasResult = false;
    let checkKey: string | undefined;
    let reclaimableBytes = 0;
    for (const copy of copies) {
      const protection = trimProtection(item, copy, pinned);
      if (protection.check) {
        hasCheck = true;
        if (item.record.checkLink?.version === copy.number)
          checkKey = item.record.checkLink.checkId;
      }
      if (protection.result) hasResult = true;
      if (
        copy.number !== item.record.version &&
        !protection.check &&
        !protection.result &&
        !protection.pin
      )
        reclaimableBytes += copy.bytes;
    }
    const kept: LargestKept[] = [];
    if (hasCheck)
      kept.push({
        kind: "check",
        label: checkKey ? `Kept: backs ${checkKey}` : "Kept: backs a check",
      });
    if (hasResult) kept.push({ kind: "result", label: "Kept: in a result" });
    return [
      {
        id: item.record.id,
        title: item.record.title,
        preview: spaceFileThumbnail(item.record),
        bytes,
        versionCount: copies.length,
        kept,
        reclaimableBytes,
        ageDays: item.record.days,
      },
    ];
  });
}

export function acceptedLately(
  files: readonly LibraryFile[],
): AcceptedResult[] {
  const groups = new Map<
    string,
    {
      files: LibraryFile[];
      lead: LibraryFile;
      task: ReturnType<typeof taskOf>;
      days: number;
    }
  >();
  for (const file of files) {
    if (
      file.draft ||
      file.review !== "accepted" ||
      file.days > 30 ||
      file.role === "supporting" ||
      file.parent
    )
      continue;
    const key = file.task || `file:${file.id}`;
    const group = groups.get(key);
    if (group) {
      group.files.push(file);
      group.days = Math.min(group.days, file.days);
    } else {
      groups.set(key, {
        files: [file],
        lead: file,
        task: taskOf(file),
        days: file.days,
      });
    }
  }
  return [...groups.entries()].map(([key, group]) => {
    const { lead, task } = group;
    const accepter = lead.reviewer ?? task.sponsor;
    return {
      id: key,
      name: lead.task ? task.title : lead.title,
      files: group.files.map((file) => ({
        id: file.id,
        title: file.title,
        preview: spaceFileThumbnail(file),
        age: dayLabel(file.days),
        version: `v${String(file.version)}`,
      })),
      agent: task.agent,
      accepter: { kind: "person", name: accepter },
      goal: goals[task.goal] ?? task.goal,
      acceptedDays: group.days,
      age: dayLabel(group.days),
    };
  });
}

const checkStates: Readonly<Record<string, CheckPipState>> = {
  passed: "passed",
  claimed: "says",
  failed: "failed",
  unchecked: "unchecked",
  cleared: "cleared",
  frozen: "frozen",
  proposed: "proposed",
};

export function fileGoals(
  files: readonly LibraryFile[],
  goalRecords: readonly GoalListGoal[] = [],
): GoalRow[] {
  const meta = new Map(goalRecords.map((goal) => [goal.key, goal]));
  const groups = new Map<
    string,
    { file: LibraryFile; task: ReturnType<typeof taskOf> }[]
  >();
  for (const file of files) {
    if (file.draft || file.role === "supporting" || file.parent) continue;
    const task = taskOf(file);
    const key = task.goal;
    const list = groups.get(key) ?? [];
    list.push({ file, task });
    groups.set(key, list);
  }
  return [...groups.entries()].flatMap(([key, entries]) => {
    let toReview = 0;
    let returned = 0;
    let accepted = 0;
    let delivered = 0;
    for (const { file } of entries) {
      if (file.review === "to-review") toReview += 1;
      else if (file.review === "returned" || file.review === "declined")
        returned += 1;
      else if (file.review === "accepted") accepted += 1;
      else delivered += 1;
    }
    const newest = entries.toSorted(
      (a, b) =>
        a.file.days - b.file.days ||
        Number(Boolean(b.file.updated)) - Number(Boolean(a.file.updated)) ||
        b.file.version - a.file.version ||
        a.file.title.localeCompare(b.file.title),
    )[0];
    if (!newest) return [];
    const deliveryDays = entries
      .filter(
        ({ file }) => file.review === "delivered" || file.review === "accepted",
      )
      .map(({ file }) => file.days);
    const recentDays = deliveryDays.length
      ? Math.min(...deliveryDays)
      : newest.file.days;
    const record = meta.get(key);
    const checks: GoalCheck[] = (record?.checks ?? []).map((check) => ({
      key: check.id,
      text: check.title,
      state: checkStates[check.state] ?? "unchecked",
    }));
    return [
      {
        id: key,
        name:
          goals[key] ?? record?.title ?? (key === "unfiled" ? "Unfiled" : key),
        unfiled: key === "unfiled",
        toReview,
        returned,
        accepted,
        delivered,
        newest: {
          title: newest.file.title,
          preview: spaceFileThumbnail(newest.file),
        },
        health: record?.health,
        checks,
        recentDays,
      },
    ];
  });
}

export function sinceYouLooked(files: readonly LibraryFile[]): SinceLooked {
  const groups = new Map<string, SinceLooked["goals"][number]>();
  const changed: LibraryFile[] = [];
  for (const file of files) {
    if (
      file.draft ||
      file.days > 7 ||
      file.role === "supporting" ||
      file.parent
    )
      continue;
    const task = taskOf(file);
    const id = task.goal;
    const row = groups.get(id) ?? {
      id,
      name: goals[id] ?? (id === "unfiled" ? "Unfiled" : id),
      newFiles: 0,
      newVersions: 0,
      verdicts: 0,
    };
    if (file.version > 1) row.newVersions += 1;
    else row.newFiles += 1;
    if (
      file.review === "accepted" ||
      file.review === "returned" ||
      file.review === "declined"
    )
      row.verdicts += 1;
    groups.set(id, row);
    changed.push(file);
  }
  const newest = changed
    .toSorted(
      (a, b) =>
        a.days - b.days ||
        Number(Boolean(b.updated)) - Number(Boolean(a.updated)) ||
        b.version - a.version ||
        a.title.localeCompare(b.title),
    )
    .slice(0, 3);
  return {
    goals: [...groups.values()],
    newest: newest.map((file) => ({
      id: file.id,
      title: file.title,
      preview: spaceFileThumbnail(file),
    })),
  };
}

const openedFiles = [
  { id: "press", minutes: 15 },
  { id: "plan", minutes: 35 },
  { id: "launch-deck", minutes: 120 },
  { id: "faq", minutes: 300 },
  { id: "handover", minutes: 1440 },
  { id: "refund-cap", minutes: 2880 },
  { id: "board-notes", minutes: 4320 },
] as const;

export function recentFiles(
  files: readonly LibraryFile[],
  reader = "Elena Ortiz",
): RecentFile[] {
  const byId = new Map(files.map((file) => [file.id, file]));
  const entries = new Map<string, RecentFile>();
  for (const { id, minutes } of openedFiles) {
    const file = byId.get(id);
    if (!file || file.draft) continue;
    const task = taskOf(file);
    entries.set(id, {
      id: file.id,
      title: file.title,
      preview: spaceFileThumbnail(file),
      note: `opened ${ageLabel(minutes)}`,
      madeForReader: task.sponsor === reader,
      minutes,
    });
  }
  for (const file of files) {
    if (
      file.draft ||
      file.role === "supporting" ||
      file.parent ||
      entries.has(file.id)
    )
      continue;
    const task = taskOf(file);
    if (!file.task || task.sponsor !== reader) continue;
    entries.set(file.id, {
      id: file.id,
      title: file.title,
      preview: spaceFileThumbnail(file),
      note: "for you",
      madeForReader: true,
      minutes: file.days * 1440 + (file.updated ? 0 : 1),
    });
  }
  return [...entries.values()];
}

const kindLabels: Record<string, string> = {
  documents: "Documents",
  slides: "Slides",
  data: "Spreadsheets and data",
  images: "Images",
  media: "Video and audio",
  web: "Web pages",
  code: "Code",
  archives: "Archives",
  links: "Links",
};

const kindMap: Record<LibraryFile["kind"], string> = {
  document: "documents",
  email: "documents",
  pdf: "documents",
  sheet: "data",
  deck: "slides",
  image: "images",
  video: "media",
  archive: "archives",
  link: "links",
};

const kindBytes: Record<LibraryFile["kind"], number> = {
  document: 240_000,
  email: 42_000,
  pdf: 1_400_000,
  sheet: 680_000,
  deck: 4_200_000,
  image: 1_800_000,
  video: 12_000_000,
  archive: 2_600_000,
  link: 64_000,
};

export function fileKinds(files: readonly LibraryFile[]): KindCount[] {
  const groups = new Map<
    string,
    {
      count: number;
      bytes: number;
      sources: Map<string, { count: number; bytes: number }>;
    }
  >();
  for (const file of files) {
    if (file.draft || file.role === "supporting" || file.parent) continue;
    const id =
      file.kind === "link"
        ? "links"
        : (file.technicalKind ?? kindMap[file.kind]);
    const bytes =
      file.bytes ??
      kindBytes[file.kind] + Math.max(0, file.version - 1) * 100_000;
    const group = groups.get(id) ?? {
      count: 0,
      bytes: 0,
      sources: new Map<string, { count: number; bytes: number }>(),
    };
    group.count += 1;
    group.bytes += bytes;
    if (id === "links") {
      const source = file.host ?? "Unknown source";
      const entry = group.sources.get(source) ?? { count: 0, bytes: 0 };
      entry.count += 1;
      entry.bytes += bytes;
      group.sources.set(source, entry);
    }
    groups.set(id, group);
  }
  return [...groups.entries()].map(([id, group]) => ({
    id,
    label: kindLabels[id] ?? id,
    count: group.count,
    bytes: group.bytes,
    ...(id === "links" && group.sources.size
      ? {
          sources: [...group.sources.entries()].map(([source, value]) => ({
            id: source.toLowerCase().replace(/[^a-z0-9]+/gu, "-"),
            source,
            ...value,
          })),
        }
      : {}),
  }));
}
