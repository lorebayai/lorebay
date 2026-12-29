"use client";

import { useCallback, useMemo, useState, useSyncExternalStore } from "react";

export type DisplayChoice = {
  view?: string;
  group?: string;
  sort?: string;
  facts: Readonly<Record<string, boolean>>;
};

export type DisplayChoiceDefaults = {
  view?: string;
  group?: string;
  sort?: string;
  facts?: Readonly<Record<string, boolean>>;
};

export type UseDisplayChoiceOptions = {
  listKind: string;
  person?: string;
  defaults: DisplayChoiceDefaults;
  allowedViews?: readonly string[];
  allowedGroups?: readonly string[];
  allowedSorts?: readonly string[];
};

const changes = new EventTarget();
const ALL_CHANGES = "lorebay.display:*";
const memoryOverrides = new Map<string, string | null>();
const parsedCache = new Map<
  string,
  { raw: string | null; value: DisplayChoice }
>();

function storageKey(listKind: string, person: string) {
  return `lorebay.display.${encodeURIComponent(listKind)}:${encodeURIComponent(person)}`;
}

let storageBound = false;

function bindStorageListener() {
  if (storageBound || typeof window === "undefined") return;
  storageBound = true;
  window.addEventListener("storage", (event) => {
    if (event.key === null) {
      memoryOverrides.clear();
      parsedCache.clear();
      changes.dispatchEvent(new Event(ALL_CHANGES));
      return;
    }
    memoryOverrides.delete(event.key);
    parsedCache.delete(event.key);
    changes.dispatchEvent(new Event(event.key));
  });
}

function readRaw(key: string): string | null {
  bindStorageListener();
  if (memoryOverrides.has(key)) return memoryOverrides.get(key) ?? null;
  if (typeof window === "undefined") return null;
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeRaw(key: string, value: string | null) {
  bindStorageListener();
  try {
    if (value === null) window.localStorage.removeItem(key);
    else window.localStorage.setItem(key, value);
    memoryOverrides.delete(key);
  } catch {
    // Keep the write in memory when storage refuses writes (for example quota full).
    memoryOverrides.set(key, value);
  }
  parsedCache.delete(key);
  changes.dispatchEvent(new Event(key));
}

function isAllowed(
  value: unknown,
  allowed: readonly string[] | undefined,
): value is string {
  return typeof value === "string" && (!allowed || allowed.includes(value));
}

function parseStored(
  raw: string | null,
  defaults: DisplayChoiceDefaults,
  allowedViews?: readonly string[],
  allowedGroups?: readonly string[],
  allowedSorts?: readonly string[],
): DisplayChoice {
  const defaultFacts = defaults.facts ?? {};
  const result: {
    view?: string;
    group?: string;
    sort?: string;
    facts: Record<string, boolean>;
  } = {
    ...(defaults.view !== undefined ? { view: defaults.view } : {}),
    ...(defaults.group !== undefined ? { group: defaults.group } : {}),
    ...(defaults.sort !== undefined ? { sort: defaults.sort } : {}),
    facts: { ...defaultFacts },
  };
  if (!raw) return result;
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return result;
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    return result;
  }
  const record = parsed as Record<string, unknown>;
  if (defaults.view !== undefined && isAllowed(record.view, allowedViews)) {
    result.view = record.view;
  }
  if (defaults.group !== undefined && isAllowed(record.group, allowedGroups)) {
    result.group = record.group;
  }
  if (defaults.sort !== undefined && isAllowed(record.sort, allowedSorts)) {
    result.sort = record.sort;
  }
  if (
    typeof record.facts === "object" &&
    record.facts !== null &&
    !Array.isArray(record.facts)
  ) {
    for (const [id, shown] of Object.entries(record.facts)) {
      if (id in defaultFacts && typeof shown === "boolean") {
        result.facts[id] = shown;
      }
    }
  }
  return result;
}

function serializeNonDefault(
  next: DisplayChoice,
  defaults: DisplayChoiceDefaults,
): string | null {
  const defaultFacts = defaults.facts ?? {};
  const out: {
    view?: string;
    group?: string;
    sort?: string;
    facts?: Record<string, boolean>;
  } = {};
  if (next.view !== undefined && next.view !== defaults.view) {
    out.view = next.view;
  }
  if (next.group !== undefined && next.group !== defaults.group) {
    out.group = next.group;
  }
  if (next.sort !== undefined && next.sort !== defaults.sort) {
    out.sort = next.sort;
  }
  const facts: Record<string, boolean> = {};
  for (const [id, defaultValue] of Object.entries(defaultFacts)) {
    const nextValue = next.facts[id];
    if (nextValue !== undefined && nextValue !== defaultValue) {
      facts[id] = nextValue;
    }
  }
  if (Object.keys(facts).length > 0) out.facts = facts;
  return Object.keys(out).length > 0 ? JSON.stringify(out) : null;
}

function buildDefaultChoice(defaults: DisplayChoiceDefaults): DisplayChoice {
  return {
    ...(defaults.view !== undefined ? { view: defaults.view } : {}),
    ...(defaults.group !== undefined ? { group: defaults.group } : {}),
    ...(defaults.sort !== undefined ? { sort: defaults.sort } : {}),
    facts: { ...(defaults.facts ?? {}) },
  };
}

export function useDisplayChoice({
  listKind,
  person,
  defaults,
  allowedViews,
  allowedGroups,
  allowedSorts,
}: UseDisplayChoiceOptions): readonly [
  choice: DisplayChoice,
  update: (patch: {
    view?: string;
    group?: string;
    sort?: string;
    facts?: Readonly<Record<string, boolean>>;
  }) => void,
  reset: () => void,
] {
  const hasPerson = typeof person === "string" && person.length > 0;
  const key = hasPerson ? storageKey(listKind, person) : "";
  const [localChoice, setLocalChoice] = useState<DisplayChoice>(() =>
    buildDefaultChoice(defaults),
  );
  const serverSnapshot = useMemo(
    () => buildDefaultChoice(defaults),
    [defaults],
  );

  const subscribe = useCallback(
    (listener: () => void) => {
      if (!hasPerson) return () => {};
      bindStorageListener();
      changes.addEventListener(key, listener);
      changes.addEventListener(ALL_CHANGES, listener);
      return () => {
        changes.removeEventListener(key, listener);
        changes.removeEventListener(ALL_CHANGES, listener);
      };
    },
    [hasPerson, key],
  );

  const getSnapshot = useCallback((): DisplayChoice => {
    if (!hasPerson) return serverSnapshot;
    const raw = readRaw(key);
    const cached = parsedCache.get(key);
    if (cached && cached.raw === raw) return cached.value;
    const value = parseStored(
      raw,
      defaults,
      allowedViews,
      allowedGroups,
      allowedSorts,
    );
    parsedCache.set(key, { raw, value });
    return value;
  }, [
    allowedGroups,
    allowedSorts,
    allowedViews,
    defaults,
    hasPerson,
    key,
    serverSnapshot,
  ]);

  const stored = useSyncExternalStore(
    subscribe,
    getSnapshot,
    () => serverSnapshot,
  );

  const choice = hasPerson ? stored : localChoice;

  const update = useCallback(
    (patch: {
      view?: string;
      group?: string;
      sort?: string;
      facts?: Readonly<Record<string, boolean>>;
    }) => {
      const merge = (current: DisplayChoice): DisplayChoice => ({
        view: patch.view !== undefined ? patch.view : current.view,
        group: patch.group !== undefined ? patch.group : current.group,
        sort: patch.sort !== undefined ? patch.sort : current.sort,
        facts: patch.facts
          ? { ...current.facts, ...patch.facts }
          : current.facts,
      });
      if (!hasPerson) {
        setLocalChoice(merge);
        return;
      }
      const next = merge(getSnapshot());
      writeRaw(key, serializeNonDefault(next, defaults));
    },
    [defaults, getSnapshot, hasPerson, key],
  );

  const reset = useCallback(() => {
    if (!hasPerson) {
      setLocalChoice(buildDefaultChoice(defaults));
      return;
    }
    writeRaw(key, null);
  }, [defaults, hasPerson, key]);

  return [choice, update, reset] as const;
}
