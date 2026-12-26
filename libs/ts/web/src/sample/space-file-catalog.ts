import type {
  FileCopy,
  FileViewRecord,
} from "../views/spaces/files/file-view/file-record";
import type { SavedPin } from "./story-pins";
import { fileFixtures } from "./space-files";
import {
  allFiles,
  filesResultTask,
  initialFilePins,
  spaceFileThumbnail,
  taskOf,
  type FileCheckLink,
  type LibraryFile,
  type SpaceFilePins,
} from "./space-files-data";
const dayLabel = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});
type Stored = Readonly<Partial<Record<string, FileViewRecord>>>;
export type StoredCopy = FileCopy & {
  bytes: number;
  facts?: string;
  copiedAsOf?: string;
  checkLink?: FileCheckLink;
};
type FileSeed = {
  details?: Partial<Omit<FileViewRecord, "versions" | "pins">>;
  record: LibraryFile;
  checkGoalHref?: string;
  checkGoalId?: string;
  versions: readonly StoredCopy[];
  keep: Readonly<Record<number, "check" | "result" | undefined>>;
};
const megabyte = 1_000_000;
export const gigabyte = 1_000 * megabyte;

function copyBytes(file: LibraryFile, source?: string) {
  if (file.kind === "link") return 0;
  return (
    file.bytes ??
    (source === undefined
      ? 256 * 1024
      : new TextEncoder().encode(source).byteLength)
  );
}

export function trimProtection(
  item: FileSeed,
  copy: StoredCopy,
  pinned?: number,
) {
  return {
    pin: pinned === copy.number,
    check: !!(
      copy.checkIds?.length ||
      copy.verified?.length ||
      (copy.restoredFrom === undefined && copy.checkLink) ||
      item.keep[copy.number] === "check"
    ),
    result: copy.result !== undefined || item.keep[copy.number] === "result",
  };
}

export type Catalog = {
  limits: {
    current: number;
    older: number;
    evidence: number;
    other: number;
    cap?: number;
  };
  versions: Readonly<Record<string, FileSeed>>;
  pinSeed: SpaceFilePins;
};

export function restoreCatalogCopy(
  item: Catalog["versions"][string],
  selected: StoredCopy,
  by: string,
  date: string,
) {
  const number = Math.max(...item.versions.map((copy) => copy.number)) + 1;
  const restored: StoredCopy = {
    number,
    basis: selected.basis,
    source: selected.source,
    date,
    size: selected.size,
    facts: selected.facts,
    bytes: selected.bytes,
    author: { name: by },
    restoredFrom: selected.number,
    picture: selected.picture,
    preview: selected.preview,
    verdict: "delivered",
  };
  return {
    ...item,
    record: {
      ...item.record,
      submittedVersion: item.record.submittedVersion ?? item.record.version,
      version: number,
    },
    versions: [restored, ...item.versions],
  };
}

export function versionVerdict(review: string): FileCopy["verdict"] {
  if (review === "to-review") return "to review";
  return review === "accepted" ||
    review === "returned" ||
    review === "declined" ||
    review === "delivered"
    ? review
    : undefined;
}

const emptyFileScenarios = new Set([
  "empty",
  "empty-lead",
  "empty-viewer",
  "no-files-with-checks",
]);

export function landedFile(file: LibraryFile, landed: Stored) {
  const record = landed[file.id];
  return record?.task?.key === file.task && record.filename === file.filename
    ? record
    : undefined;
}

function storyRecord(
  file: LibraryFile,
  landed: Stored,
  resultVersion?: number,
): FileSeed {
  const task = taskOf(file);
  const claim = landedFile(file, landed);
  const numbers = [
    file.version,
    ...(file.olderVersions ?? [])
      .map(({ number }) => number)
      .sort((a, b) => b - a),
  ];
  const writer = { name: task.agent, harness: task.vendor };
  const versions = numbers.map((number): StoredCopy => {
    const version = claim?.versions.find(
      (version) => version.number === number,
    );
    const older = file.olderVersions?.find((item) => item.number === number);
    const primary = number === file.version;
    const source = primary ? (version?.source ?? file.body) : version?.source;
    return {
      ...version,
      number,
      basis: version?.basis ?? number,
      date:
        version?.date ??
        dayLabel.format(Date.UTC(2026, 10, 25 - file.days - (primary ? 0 : 4))),
      size:
        older?.mb !== undefined
          ? `${String(older.mb)} MB`
          : (version?.size ?? "Stored"),
      facts: primary ? file.facts : undefined,
      copiedAsOf:
        file.evidenceSnapshot?.version === number
          ? file.evidenceSnapshot.asOf
          : undefined,
      author: version?.author ?? writer,
      verdict:
        number === (file.submittedVersion ?? file.version)
          ? versionVerdict(file.review)
          : version?.verdict,
      result:
        number === (file.submittedVersion ?? file.version) &&
        file.role !== "supporting"
          ? resultVersion
          : version?.result,
      source,
      bytes:
        older?.mb === undefined
          ? copyBytes(primary ? file : { ...file, bytes: undefined }, source)
          : older.mb * megabyte,
      preview: claim?.document
        ? undefined
        : spaceFileThumbnail(
            primary
              ? file
              : { ...file, coverExcerpt: undefined, coverImage: undefined },
          ),
      checkIds: version?.checkIds,
      checkLink:
        file.checkLink?.version === number ? file.checkLink : undefined,
    };
  });
  return {
    record: file,
    checkGoalHref: claim?.goal?.href,
    checkGoalId: claim?.goal?.id,
    versions,
    keep: Object.fromEntries(
      file.olderVersions?.map((item) => [item.number, item.keptBy]) ?? [],
    ),
  };
}
export function landedFiles(): Stored {
  return Object.fromEntries(
    fileFixtures("default").map((file) => [file.id, file]),
  );
}
function nearStorage(state: string) {
  return [
    "near-limit",
    "near-limit-admin",
    "trim",
    "trimmed",
    "storage-stop",
    "storage-past",
    "storage-trend",
  ].includes(state);
}

export function fileCatalog(
  state: string,
  reader: string,
  landed = landedFiles(),
): Catalog {
  const empty = emptyFileScenarios.has(state);
  const initial = empty
    ? []
    : allFiles(state === "worst-case", state === "evidence-covered");
  const near = nearStorage(state);
  const other =
    state === "storage-past"
      ? 61.4
      : state === "storage-stop"
        ? 55
        : near
          ? 53
          : 102;
  const resultVersions = new Map(
    [...new Set(initial.map(({ task }) => task))].map((key) => [
      key,
      filesResultTask(key, initial)?.version,
    ]),
  );
  return {
    limits: {
      current: (empty ? 0 : near ? 49 : 24) * gigabyte,
      older: (empty ? 0 : 12) * gigabyte,
      evidence: (empty ? 0 : near ? 4 : 6) * gigabyte,
      other: other * gigabyte,
      cap:
        state === "storage-no-limit"
          ? undefined
          : (near && state !== "storage-trend" ? 120 : 320) * gigabyte,
    },
    versions: Object.fromEntries(
      initial.map((file) => {
        const seed = storyRecord(file, landed, resultVersions.get(file.task));
        if (state !== "trimmed") return [file.id, seed];
        return [
          file.id,
          {
            ...seed,
            versions: seed.versions.map((copy) =>
              copy.number !== file.version &&
              copy.bytes > 0 &&
              !Object.values(trimProtection(seed, copy, file.pinned)).some(
                Boolean,
              )
                ? {
                    ...copy,
                    deleted: {
                      by: reader,
                      date: "Nov 25",
                      reason: "old drafts",
                    },
                  }
                : copy,
            ),
          },
        ];
      }),
    ),
    pinSeed: initialFilePins(initial),
  };
}

export function catalogPinSeed(catalog: Catalog, space: string): SavedPin[] {
  return Object.entries(catalog.pinSeed).flatMap(([id, pin]) => {
    const file = catalog.versions[id]?.record;
    if (!pin || !file) return [];
    const kind = file.kind === "link" ? "link" : "file";
    return [
      {
        ...pin,
        space,
        id,
        kind,
        title: file.title,
        version: kind === "file" ? pin.version : undefined,
      },
    ];
  });
}

export function catalogFilePins(
  catalog: Catalog,
  pins: readonly SavedPin[],
): SpaceFilePins {
  return Object.fromEntries(
    pins.flatMap(({ id, kind, version, by, order }) => {
      const stored = catalog.versions[id];
      if (!stored || (kind !== "file" && kind !== "link")) return [];
      const number = version ?? stored.record.version;
      return [[id, { version: number, by, order }]];
    }),
  );
}
