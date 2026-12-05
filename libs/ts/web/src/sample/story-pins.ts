import type { PinnedRecord } from "@lorebay/ui/pinned";
import type { PinUndoFeedback } from "../shell/pin-undo";

export type PinRecord = {
  space: string;
  id: string;
  kind: PinnedRecord["kind"];
  title: string;
  version?: number;
  knowledgeAttachmentHref?: string;
  tile?: Extract<PinnedRecord, { access: "open" }>;
};

export type SavedPin = PinRecord & { by: string; order: number };

export type PinReader = { id: string; name: string; namespace: string };
export type PinAccess = { readable: boolean; writable: boolean; lead: boolean };
export type PinDestination =
  { kind: "space"; space: string } | { kind: "home"; reader: PinReader };

type RemovedPin = { pin: SavedPin; revision: number };
type PinResult = { removed?: RemovedPin } | { refusal: string };
type CheckRecord = (record: PinRecord) => string | undefined;
type SpacePinSeed = { pins: readonly SavedPin[]; adopt?: () => void };

export const homeFull = "Home holds up to 100 pins. Unpin one to pin another.";

const cannotRead = "You can no longer open this record.";
const cannotWrite =
  "Only an owner or admin of a writable space can change its pins.";
const staleUndo = "This pin changed after you unpinned it.";

function tupleKey(parts: readonly string[]) {
  return parts.map((part) => String(part.length) + "/" + part).join("");
}

export function pinKey(record: PinRecord) {
  return tupleKey([record.space, record.kind, record.id]);
}

function destinationKey(destination: PinDestination) {
  return destination.kind === "space"
    ? tupleKey(["space", destination.space])
    : tupleKey(["home", destination.reader.namespace, destination.reader.id]);
}

export function pinNoticeKey(destination: PinDestination, record: PinRecord) {
  return tupleKey([destinationKey(destination), pinKey(record)]);
}

export function belongsOnHome(record: PinRecord) {
  return record.kind !== "file" && record.kind !== "link";
}

export function proposalPinRefusals(
  attachments: readonly { id: string; name: string; open: boolean }[],
) {
  const refusals = new Map<string, string | undefined>();
  for (const { id, name, open } of attachments) {
    if (open)
      refusals.set(
        id,
        `${name} is in a change still waiting; pin it once the change is approved.`,
      );
    else if (!refusals.has(id)) refusals.set(id, undefined);
  }
  return refusals;
}

function savedRecord(record: PinRecord) {
  return belongsOnHome(record) ? { ...record, tile: undefined } : record;
}

export class StoryPins {
  private listeners = new Set<() => void>();
  private clock = 0;
  private collections = new Map<string, readonly SavedPin[]>();
  private seeded = new Set<string>();
  private nextOrders = new Map<string, number>();
  private revisions = new Map<string, number>();
  private recordChecks = new Map<string, CheckRecord>();
  private pinGuards = new Map<string, CheckRecord>();
  private scopeAccess = new Map<string, Map<symbol, PinAccess>>();
  private routeReader?: PinReader;
  private spaceSeeds = new Map<string, () => SpacePinSeed | undefined>();
  private routeAccess?: (
    space: string,
    reader: PinReader,
    record: PinRecord,
  ) => Partial<PinAccess>;
  private notice: { text: string; revision: number } | undefined;
  private feedback?: PinUndoFeedback;

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  snapshot = () => this.clock;

  private publish() {
    this.clock += 1;
    for (const listener of this.listeners) listener();
  }

  get refusal() {
    return this.notice;
  }

  get pinFeedback() {
    return this.feedback;
  }

  rememberFeedback(feedback: PinUndoFeedback | undefined) {
    this.feedback = feedback;
    return () => {
      if (this.feedback === feedback) this.feedback = undefined;
    };
  }

  refuse(text: string): false {
    this.notice = { text, revision: this.clock + 1 };
    this.publish();
    return false;
  }

  rememberAccess(space: string, reader: PinReader, access: PinAccess) {
    const key = this.accessKey(space, reader);
    const sources = this.scopeAccess.get(key) ?? new Map<symbol, PinAccess>();
    const source = Symbol();
    sources.set(source, access);
    this.scopeAccess.set(key, sources);
    return () => {
      sources.delete(source);
      if (!sources.size) this.scopeAccess.delete(key);
    };
  }

  useRouteAccess(check: typeof this.routeAccess, reader?: PinReader) {
    this.routeAccess = check;
    this.routeReader = reader;
    return () => {
      if (this.routeAccess !== check) return;
      this.routeAccess = undefined;
      this.routeReader = undefined;
    };
  }

  private sameReader(first: PinReader, second: PinReader) {
    return first.id === second.id && first.namespace === second.namespace;
  }

  private accessKey(space: string, reader: PinReader) {
    return tupleKey([space, reader.namespace, reader.id]);
  }

  rememberSpaceSeed(
    space: string,
    source: () => SpacePinSeed | undefined,
    fallback = false,
  ) {
    if (!fallback || !this.spaceSeeds.has(space))
      this.spaceSeeds.set(space, source);
  }

  checkRecord(record: PinRecord, check: CheckRecord) {
    this.recordChecks.set(pinKey(record), check);
  }

  guardPin(record: PinRecord, check: CheckRecord) {
    this.pinGuards.set(pinKey(record), check);
  }

  readable(record: PinRecord, reader: PinReader) {
    return (
      this.access(record, reader).readable &&
      !this.recordChecks.get(pinKey(record))?.(record)
    );
  }

  private access(record: PinRecord, reader: PinReader) {
    const sources = this.scopeAccess.get(this.accessKey(record.space, reader));
    const local = sources && [...sources.values()].at(-1);
    const routed = this.routeAccess?.(record.space, reader, record);
    return {
      readable: routed?.readable ?? local?.readable ?? true,
      writable: routed?.writable ?? local?.writable ?? false,
      lead: routed?.lead ?? local?.lead ?? false,
    };
  }

  pins(destination: PinDestination, fallback: readonly SavedPin[] = []) {
    const key = destinationKey(destination);
    const current = this.collections.get(key) ?? [];
    if (this.seeded.has(key) || !fallback.length) return current;
    const existing = new Set(current.map(pinKey));
    return [
      ...fallback.filter((pin) => !existing.has(pinKey(pin))),
      ...current,
    ].sort((a, b) => a.order - b.order);
  }

  seed(destination: PinDestination, pins: readonly SavedPin[]) {
    const key = destinationKey(destination);
    if (this.seeded.has(key)) return;
    this.adoptSeed(key, pins);
    this.publish();
  }

  private adoptSeed(key: string, pins: readonly SavedPin[]) {
    this.seeded.add(key);
    const current = this.collections.get(key) ?? [];
    const existing = new Set(current.map(pinKey));
    const records = [
      ...pins
        .filter((pin) => !existing.has(pinKey(pin)))
        .map((pin) => ({ ...pin, ...savedRecord(pin) })),
      ...current,
    ].sort((a, b) => a.order - b.order);
    this.collections.set(key, records);
    this.nextOrders.set(
      key,
      Math.max(-1, ...records.map(({ order }) => order)) + 1,
    );
  }

  change(
    destination: PinDestination,
    record: PinRecord,
    reader: PinReader,
    pinned: boolean,
    undo?: RemovedPin,
  ): PinResult {
    const key = destinationKey(destination);
    const recordKey = pinKey(record);
    const mutationKey = pinNoticeKey(destination, record);
    if (
      (this.routeReader && !this.sameReader(this.routeReader, reader)) ||
      (destination.kind === "home" &&
        !this.sameReader(destination.reader, reader))
    )
      return { refusal: "This pin belongs to another reader or namespace." };
    const target = undo?.pin ?? record;
    const access = this.access(target, reader);
    const personalRemoval = destination.kind === "home" && !pinned;
    if (!personalRemoval && !access.readable) return { refusal: cannotRead };
    if (destination.kind === "space" && (!access.writable || !access.lead))
      return { refusal: cannotWrite };
    if (destination.kind === "home" && !belongsOnHome(record))
      return {
        refusal: "Home holds goals, Knowledge entries and outlines.",
      };
    const refusal =
      !personalRemoval && this.recordChecks.get(recordKey)?.(target);
    if (refusal) return { refusal };
    const pinRefusal = pinned && this.pinGuards.get(recordKey)?.(target);
    if (pinRefusal) return { refusal: pinRefusal };
    const seed =
      !undo && destination.kind === "space" && !this.seeded.has(key)
        ? this.spaceSeeds.get(destination.space)?.()
        : undefined;
    const candidate = this.pins(destination, seed?.pins);
    const before = candidate.find((pin) => pinKey(pin) === recordKey);
    if (undo && (before || this.revisions.get(mutationKey) !== undo.revision))
      return { refusal: staleUndo };
    if (!pinned && (!before || before.version !== record.version))
      return { refusal: "This copy is no longer pinned." };
    if (
      pinned &&
      !before &&
      destination.kind === "home" &&
      candidate.length >= 100
    )
      return { refusal: homeFull };

    if (seed) {
      this.adoptSeed(key, seed.pins);
      seed.adopt?.();
    }
    const collection = this.collections.get(key) ?? [];
    const current = seed
      ? collection.find((pin) => pinKey(pin) === recordKey)
      : before;
    if (pinned && current && current.version === record.version) {
      if (seed) this.publish();
      return {};
    }
    const revision = this.clock + 1;
    this.revisions.set(mutationKey, revision);
    const rest = collection.filter((pin) => pinKey(pin) !== recordKey);
    if (!pinned && current) {
      this.collections.set(key, rest);
      this.notice = undefined;
      this.publish();
      return {
        removed: { pin: current, revision },
      };
    }

    const next = this.nextOrders.get(key) ?? 0;
    const saved = undo?.pin ?? {
      ...savedRecord(record),
      by: reader.name,
      order: current?.order ?? next,
    };
    if (!undo && !current) this.nextOrders.set(key, next + 1);
    this.collections.set(
      key,
      [...rest, saved].sort((a, b) => a.order - b.order),
    );
    this.notice = undefined;
    this.publish();
    return {};
  }

  forget(record: PinRecord) {
    const key = destinationKey({ kind: "space", space: record.space });
    const collection = this.collections.get(key);
    const current = collection?.find((pin) => pinKey(pin) === pinKey(record));
    if (
      !current ||
      (record.version !== undefined && current.version !== record.version)
    )
      return;
    this.collections.set(
      key,
      collection?.filter((pin) => pin !== current) ?? [],
    );
    this.revisions.set(tupleKey([key, pinKey(record)]), this.clock + 1);
    this.publish();
  }
}
