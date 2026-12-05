import type {
  FileRecords,
  FileViewRecord,
} from "../views/spaces/files/file-view/file-record";
import type { LinkCardRecord } from "../views/spaces/files/link-card/link-card-view";
import { world } from "@lorebay/ui/story-data";
import { useCallback, useLayoutEffect, useRef, useState } from "react";
import {
  catalogFilePins,
  catalogPinSeed,
  fileCatalog,
  landedFile,
  landedFiles,
  type Catalog,
} from "./space-file-catalog";
import type { StoryPins } from "./story-pins";

type ChangeFile = (
  file: FileViewRecord,
  change: (current: FileViewRecord) => Partial<FileViewRecord> | undefined,
) => boolean;

function useFileState<T>(initial: T) {
  const [value, setValue] = useState(initial);
  const latest = useRef(value);
  const read = useCallback(() => latest.current, []);
  const update = useCallback((change: (current: T) => T) => {
    const current = latest.current;
    const next = change(current);
    if (next === current) return false;
    latest.current = next;
    setValue(next);
    return true;
  }, []);
  return [value, update, read] as const;
}

function fileRecordsSession(
  records: FileRecords,
  update: (change: (current: FileRecords) => FileRecords) => boolean,
) {
  function registerFile(file: FileViewRecord) {
    update((current) =>
      current[file.href] ? current : { ...current, [file.href]: file },
    );
  }
  function removeFiles(hrefs: readonly string[]) {
    update((current) =>
      Object.fromEntries(
        Object.entries(current).filter(([href]) => !hrefs.includes(href)),
      ),
    );
  }
  const changeFile: ChangeFile = (file, change) => {
    return update((records) => {
      const current = records[file.href] ?? file;
      if (current.id !== file.id) return records;
      const patch = change(current);
      return patch
        ? { ...records, [file.href]: { ...current, ...patch } }
        : records;
    });
  };
  return { records, registerFile, removeFiles, changeFile };
}

export function useFileSession() {
  const [records, update] = useFileState<FileRecords>({});
  const [links, updateLinks] = useFileState<
    Partial<Record<string, LinkCardRecord>>
  >({});
  return { ...fileRecordsSession(records, update), links, updateLinks };
}

export type FileSession = ReturnType<typeof useFileSession>;

type AttachmentFiles = Readonly<Partial<Record<string, File>>>;
type AddressedFiles = { records: FileRecords; attachments: AttachmentFiles };

export type AttachmentFileSession = FileSession & {
  attachments: AttachmentFiles;
  storeAttachment: (record: FileViewRecord, file: File) => void;
};

function readFiles(
  catalog: Catalog,
  landed: ReturnType<typeof landedFiles>,
  model: StoryPins,
): FileRecords {
  const records: Partial<Record<string, FileViewRecord>> = {};
  const pins = catalogFilePins(
    catalog,
    model.pins(
      { kind: "space", space: "crew" },
      catalogPinSeed(catalog, "crew"),
    ),
  );
  for (const item of Object.values(catalog.versions)) {
    const source = landedFile(item.record, landed);
    if (!source) continue;
    const pin = pins[source.id];
    records[source.href] = {
      ...source,
      ...item.details,
      versions: item.versions.map((copy) =>
        copy.deleted
          ? {
              ...copy,
              source: undefined,
              picture: undefined,
              preview: undefined,
            }
          : copy,
      ),
      pins: pin
        ? [{ version: pin.version, by: pin.by, place: "Overview and Files" }]
        : [],
    };
  }
  return records;
}

export function useRoomFiles(model: StoryPins) {
  const [landed] = useState(landedFiles);
  const [catalog, setCatalog, readCatalog] = useFileState<Catalog | undefined>(
    undefined,
  );
  const [addressedFiles, setAddressedFiles] = useFileState<
    Readonly<Partial<Record<string, AddressedFiles>>>
  >({});
  const other = useFileSession();
  const records = {
    ...(catalog ? readFiles(catalog, landed, model) : {}),
    ...other.records,
  };
  useLayoutEffect(() => {
    if (!catalog) return;
    const scope = { kind: "space", space: "crew" } as const;
    model.seed(scope, catalogPinSeed(catalog, "crew"));
    for (const { record, versions, details } of Object.values(
      catalog.versions,
    )) {
      const kind = record.kind === "link" ? "link" : "file";
      model.checkRecord(
        { id: record.id, kind, space: "crew", title: record.title },
        (pin) =>
          details?.removed ||
          !versions.some(
            (copy) =>
              !copy.deleted && (kind === "link" || copy.number === pin.version),
          )
            ? "You can no longer open this copy."
            : undefined,
      );
    }
  }, [catalog, model]);
  const changeFile: ChangeFile = (file, change) => {
    const seed = readCatalog() ?? fileCatalog("default", world.me.name, landed);
    const match = seed.versions[file.id];
    if (!match || landedFile(match.record, landed)?.href !== file.href) {
      return other.changeFile(file, change);
    }
    return setCatalog((previous) => {
      const current = previous ?? fileCatalog("default", world.me.name, landed);
      const stored = current.versions[file.id];
      if (!stored || landedFile(stored.record, landed)?.href !== file.href)
        return previous;
      const source = readFiles(current, landed, model)[file.href];
      if (!source || source.id !== file.id) return previous;
      const patch = change(source);
      if (!patch) return previous;
      const { versions, ...details } = patch;
      const copies =
        versions?.map((copy) => {
          const original = stored.versions.find(
            ({ number }) => number === copy.number,
          );
          if (
            original &&
            source.versions.find(({ number }) => number === copy.number) ===
              copy
          )
            return original;
          const basis =
            original ??
            stored.versions.find(({ number }) => number === copy.restoredFrom);
          return {
            ...basis,
            ...copy,
            bytes: basis?.bytes ?? 0,
            preview: copy.deleted ? undefined : basis?.preview,
          };
        }) ?? stored.versions;
      const latest = versions && copies.find((copy) => !copy.deleted);
      const record =
        latest && latest.number !== stored.record.version
          ? {
              ...stored.record,
              version: latest.number,
              submittedVersion:
                stored.record.submittedVersion ?? stored.record.version,
            }
          : stored.record;
      return {
        ...current,
        versions: {
          ...current.versions,
          [file.id]: {
            ...stored,
            record,
            versions: copies,
            details: { ...stored.details, ...details },
          },
        },
      };
    });
  };
  function addressedFileSession(reader: string): AttachmentFileSession {
    const files = addressedFiles[reader] ?? { records: {}, attachments: {} };
    function update(change: (current: AddressedFiles) => AddressedFiles) {
      return setAddressedFiles((previous) => {
        const current = previous[reader] ?? { records: {}, attachments: {} };
        const next = change(current);
        return next === current ? previous : { ...previous, [reader]: next };
      });
    }
    const session = fileRecordsSession(files.records, (change) => {
      return update((current) => {
        const records = change(current.records);
        return records === current.records ? current : { ...current, records };
      });
    });
    return {
      ...session,
      attachments: files.attachments,
      storeAttachment(record, file) {
        update((current) =>
          current.attachments[record.href]
            ? current
            : {
                records: {
                  ...current.records,
                  [record.href]: record,
                },
                attachments: { ...current.attachments, [record.href]: file },
              },
        );
      },
      removeFiles(hrefs) {
        update((current) => ({
          records: Object.fromEntries(
            Object.entries(current.records).filter(
              ([href]) => !hrefs.includes(href),
            ),
          ),
          attachments: Object.fromEntries(
            Object.entries(current.attachments).filter(
              ([href]) => !hrefs.includes(href),
            ),
          ),
        }));
      },
      links: other.links,
      updateLinks: other.updateLinks,
    };
  }
  const fileSession: FileSession = { ...other, records, changeFile };
  function pinFileRecords(reader: string): FileRecords {
    return { ...records, ...addressedFiles[reader]?.records };
  }
  return {
    catalog,
    setCatalog,
    readCatalog,
    fileSession,
    addressedFileSession,
    pinFileRecords,
  };
}
