"use client";

import { useTranslations } from "#translator";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { useRouter, useSearchParams } from "next/navigation";
import { useRef, useState, type ReactNode } from "react";
import type { KnowledgeHealthItem } from "../../api/knowledge";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { useAppNavigate, useAppRefresh } from "../../shell/navigation";
import type { RouteNavigation } from "../../shell/route-navigation";
import {
  defaultOpenEntry,
  groupHealthItems,
  isFiveGroupFlag,
  knowledgeAddress,
  type FiveGroupFlag,
} from "../../views/spaces/knowledge/health/health-model";
import {
  HealthView,
  type HealthSelectedEntry,
} from "../../views/spaces/knowledge/health/health-view";
import type { Folder } from "../../views/spaces/knowledge/library/model";
import { upToDateKnowledgeAction } from "../actions/knowledge";
import { usePhone } from "./use-phone";

const markBatchLimit = 100;

export interface KnowledgeHealthClientProps {
  scene: {
    namespace: string;
    namespaceId: string;
    spaceId: string;
    spaceSlug: string;
    navigation: RouteNavigation;
  };
  webBase: string;
  reader: string;
  role: "owner" | "admin" | "contributor" | "viewer";
  canWrite: boolean;
  readOnlyReason?: string;
  items: readonly KnowledgeHealthItem[];
  folders: readonly { path: string; name: string }[];
  tree: Folder;
  folder?: string;
  nextCursor: string | null;
  selected?: { entryId: string; flag: FiveGroupFlag };
  explicitEntry?: boolean;
  openedEntry?: HealthSelectedEntry;
  entryLoadError?: string;
  hostBanner?: ReactNode;
}

function pageHref(
  base: string,
  p: { folder?: string; entry?: string; flag?: FiveGroupFlag },
) {
  const s = new URLSearchParams();
  if (p.folder) s.set("folder", p.folder);
  if (p.entry) s.set("entry", p.entry);
  if (p.entry && p.flag) s.set("flag", p.flag);
  const q = s.toString();
  return q ? `${base}?${q}` : base;
}

function mergeItems(
  base: readonly KnowledgeHealthItem[],
  extra: readonly KnowledgeHealthItem[],
) {
  const map = new Map(base.map((item) => [item.id, item]));
  for (const item of extra) if (!map.has(item.id)) map.set(item.id, item);
  return [...map.values()];
}

function pruneMarked(
  list: readonly KnowledgeHealthItem[],
  marked: readonly { id: string; cleared: readonly string[] }[],
): KnowledgeHealthItem[] {
  const clearedById = new Map<string, Set<string>>();
  for (const item of marked) {
    const set = clearedById.get(item.id) ?? new Set<string>();
    for (const code of item.cleared) set.add(code);
    clearedById.set(item.id, set);
  }
  return list.flatMap((item) => {
    const cleared = clearedById.get(item.id);
    if (!cleared) return [item];
    const flags = item.flags.filter(({ flag }) => !cleared.has(flag));
    return flags.some(({ flag }) => isFiveGroupFlag(flag))
      ? [{ ...item, flags }]
      : [];
  });
}

export function KnowledgeHealthClient(props: KnowledgeHealthClientProps) {
  const {
    scene,
    webBase,
    reader,
    role,
    canWrite,
    readOnlyReason,
    folders,
    tree,
    folder,
    selected,
    explicitEntry = false,
    openedEntry,
    entryLoadError,
    hostBanner,
  } = props;
  const t = useTranslations();
  const phone = usePhone("(width < 1000px)");
  const router = useRouter();
  const searchParams = useSearchParams();
  const navigate = useAppNavigate();
  const refresh = useAppRefresh();

  const scopeKey = `${scene.namespaceId}:${scene.spaceId}:${folder ?? ""}`;
  const [paged, setPaged] = useState<{
    key: string;
    items: readonly KnowledgeHealthItem[];
    nextCursor: string | null;
  }>({ key: scopeKey, items: [], nextCursor: props.nextCursor });
  const [loadingMore, setLoadingMore] = useState(false);
  const [loadError, setLoadError] = useState<string | undefined>();
  const [receipt, setReceipt] = useState<
    { tone: "success" | "warning"; message: string } | undefined
  >();
  const [failure, setFailure] = useState<WriteOutcome | undefined>();
  const [markPending, setMarkPending] = useState(false);
  const markingRef = useRef(false);
  const attemptRef = useRef<{ marker: string; keys: Map<string, string> }>(
    undefined,
  );

  const items = mergeItems(
    props.items,
    paged.key === scopeKey ? paged.items : [],
  );
  const nextCursor =
    paged.key === scopeKey ? paged.nextCursor : props.nextCursor;
  const baseHref = knowledgeAddress({ ...scene, webBase }, "health");
  const homeHref = knowledgeAddress({ ...scene, webBase });
  const urlHasEntry = searchParams.has("entry");
  const phoneSelected = explicitEntry && urlHasEntry ? selected : undefined;

  const keyFor = (marker: string, part: string) => {
    if (attemptRef.current?.marker !== marker) {
      attemptRef.current = { marker, keys: new Map() };
    }
    const existing = attemptRef.current.keys.get(part);
    if (existing) return existing;
    const fresh = newIdempotencyKey();
    attemptRef.current.keys.set(part, fresh);
    return fresh;
  };

  async function fetchMore() {
    if (loadingMore || !nextCursor) return;
    setLoadingMore(true);
    setLoadError(undefined);
    try {
      const search = new URLSearchParams({
        namespace: scene.namespaceId,
        space: scene.spaceId,
        cursor: nextCursor,
      });
      if (folder) search.set("folder", folder);
      const res = await fetch(
        `${webBase}/web/knowledge-health?${search.toString()}`,
        { credentials: "same-origin" },
      );
      if (!res.ok) {
        setLoadError(t("web.library.health.loadFailed"));
        return;
      }
      const data = (await res.json()) as {
        items?: KnowledgeHealthItem[];
        next_cursor?: string | null;
      };
      setPaged((cur) => ({
        key: scopeKey,
        items: mergeItems(
          cur.key === scopeKey ? cur.items : [],
          data.items ?? [],
        ),
        nextCursor: data.next_cursor ?? null,
      }));
    } catch {
      setLoadError(t("web.library.health.loadFailed"));
    } finally {
      setLoadingMore(false);
    }
  }

  function nextSelection(
    marked: readonly { id: string; cleared: readonly string[] }[],
  ) {
    const remaining = pruneMarked(items, marked);
    if (selected) {
      const same = remaining.find((item) => item.id === selected.entryId);
      const keep =
        same?.flags.find(({ flag }) => flag === selected.flag)?.flag ??
        same?.flags.find(({ flag }) => isFiveGroupFlag(flag))?.flag;
      if (same && isFiveGroupFlag(keep))
        return { entryId: same.id, flag: keep };
    }
    return defaultOpenEntry(groupHealthItems(remaining, role));
  }

  async function handleMark(
    targets: readonly { id: string; version: number }[],
  ) {
    if (!targets.length || markingRef.current) return;
    markingRef.current = true;
    setMarkPending(true);
    setReceipt(undefined);
    setFailure(undefined);
    try {
      const marker = targets
        .map(({ id, version }) => `${id}:${String(version)}`)
        .join(",");
      const allMarked: { id: string; cleared: string[] }[] = [];
      const allRefused: { message: string }[] = [];
      let hadError = false;
      let firstError: string | undefined;

      for (let i = 0; i < targets.length; i += markBatchLimit) {
        const slice = targets.slice(i, i + markBatchLimit);
        const result = await upToDateKnowledgeAction({
          namespace: scene.namespaceId,
          space: scene.spaceId,
          reader,
          entries: slice.map(({ id, version }) => ({ entry: id, version })),
          idempotencyKey: keyFor(marker, `chunk-${String(i)}`),
        });
        if (!result.ok) {
          hadError = true;
          firstError ??=
            refusalText(t, result) ?? t("web.library.reading.markFailed");
          if (result.code === "unavailable") {
            setFailure({ kind: "failed", message: firstError });
            return;
          }
          break;
        }
        allMarked.push(...result.value.marked);
        allRefused.push(...result.value.refused);
      }

      attemptRef.current = undefined;
      if (hadError && allMarked.length === 0) {
        setReceipt({
          tone: "warning",
          message: firstError ?? t("web.library.reading.markFailed"),
        });
        refresh();
        return;
      }
      if (allRefused.length > 0 || hadError) {
        const details = [
          ...allRefused.map((r) => r.message),
          ...(hadError && firstError ? [firstError] : []),
        ]
          .filter(Boolean)
          .join(" ");
        setReceipt({
          tone: "warning",
          message: t("web.library.reading.markedPartlySummary", {
            marked: allMarked.length,
            refused: allRefused.length + (hadError ? 1 : 0),
            details,
          }),
        });
      } else {
        setReceipt({
          tone: "success",
          message: t("web.library.reading.markedSummary", {
            marked: allMarked.length,
            cleared: allMarked.reduce((n, m) => n + m.cleared.length, 0),
          }),
        });
      }
      if (allMarked.length > 0) {
        setPaged((cur) =>
          cur.key === scopeKey
            ? { ...cur, items: pruneMarked(cur.items, allMarked) }
            : cur,
        );
        if (baseHref) {
          const next = nextSelection(allMarked);
          router.replace(
            pageHref(baseHref, {
              folder,
              entry: phone ? undefined : next?.entryId,
              flag: phone ? undefined : next?.flag,
            }),
          );
        }
      }
      refresh();
    } catch {
      setFailure({
        kind: "unknown",
        message: t("web.library.reading.markFailed"),
      });
    } finally {
      markingRef.current = false;
      setMarkPending(false);
    }
  }

  return (
    <HealthView
      {...scene}
      webBase={webBase}
      items={items}
      folders={folders}
      tree={tree}
      phone={phone}
      role={role}
      canWrite={canWrite}
      readOnlyReason={readOnlyReason}
      spaceBanner={hostBanner}
      folder={folder}
      hasMore={nextCursor !== null}
      loadingMore={loadingMore}
      loadError={loadError ?? entryLoadError}
      selected={phone ? phoneSelected : selected}
      openedEntry={openedEntry}
      receipt={receipt}
      failure={failure}
      markPending={markPending}
      onSelect={(entryId, flag) => {
        if (!baseHref) return;
        setReceipt(undefined);
        setFailure(undefined);
        navigate(pageHref(baseHref, { folder, entry: entryId, flag }));
      }}
      onCloseDetail={() => {
        if (baseHref) router.replace(pageHref(baseHref, { folder }));
      }}
      onFolderChange={(nextFolder) => {
        if (!baseHref) return;
        setReceipt(undefined);
        setFailure(undefined);
        navigate(pageHref(baseHref, { folder: nextFolder }));
      }}
      onLoadMore={() => {
        void fetchMore();
      }}
      onRetry={() => {
        if (entryLoadError) refresh();
        else if (nextCursor !== null) void fetchMore();
        else refresh();
      }}
      onBack={() => {
        if (homeHref) navigate(homeHref);
      }}
      onOpenEntry={(entry) => {
        navigate(entry.href);
      }}
      onEditEntry={(entry) => {
        navigate(entry.editHref ?? `${entry.href}?edit=1`);
      }}
      onOpenWaiting={(href) => {
        navigate(href);
      }}
      onMark={handleMark}
    />
  );
}
