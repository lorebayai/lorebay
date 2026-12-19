import type {
  FileDraft,
  LargestFile,
  LargestKept,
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
