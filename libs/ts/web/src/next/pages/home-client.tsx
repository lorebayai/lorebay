"use client";

import { useLocale, useTimeZone, useTranslations } from "#translator";
import { useRouter } from "next/navigation";
import {
  useContext,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import type { Home, HomeLayoutAnswer, HomeWidgetAnswer } from "../../api/home";
import { isReleased } from "../../capabilities";
import { matchRoute, type HintKind } from "../../routes";
import { FrameContext } from "../../shell/frame-context";
import { rebase } from "../../shell/layout-rebase";
import { LostAccessBanner } from "../../shell/lost-access-banner";
import {
  takesSpaces,
  widgetKind,
  type WidgetKind,
} from "../../views/home/home-page/catalog";
import type { LayoutItem } from "../../views/home/home-page/layout";
import {
  HomePageView,
  SaveRefused,
} from "../../views/home/home-page/home-page-view";
import type { HomeSecondaryData } from "../../views/home/home-page/secondary";
import { fileNameKind } from "../../views/spaces/tasks/task-page/files-model";
import {
  homeWidgetLimit,
  type HomeEdit,
  type HomeLayout,
  type HomeMode,
  type HomeWidgetStatus,
} from "../../views/home/home-page/model";
import type { PersonalUpdate } from "../../views/home/personal-namespace/personal-namespace-model";
import { basedRouteHref } from "../../shell/route-navigation";
import type { Preferences } from "../../views/home/home-page/widget-options";
import {
  changeKinds,
  homeWidgetCode,
  homeWidgetServed,
  homeWidgets,
  type HomeSource,
} from "../../widgets";
import {
  changeHomeTemplateAction,
  dismissHomeSetupAction,
  saveHomeAction,
  type HomeWriteResult,
} from "../actions/home";
import { answerRequestAction } from "../actions/request";
import { newIdempotencyKey } from "../../shell/action-result";
import { ConnectAi } from "./connect-ai-client";
import { CurrentPageHints, type PageHint } from "../layouts/current-namespace";
import { HoldMove } from "../layouts/moved-address";
import type { Connect } from "./connect-ai-data";
import type { HomeAnswers } from "./home-data";
import { homeSources, joinHome, neededSources } from "./home-reads";
import { useHomeStorage } from "./home-storage";
import { useDecisionOutcomes } from "./request-held";
import { buildTilePreview } from "./tile-preview-view";
import { usePhone } from "./use-phone";
import { useSources } from "./use-sources";

const homeHintSources: Partial<Record<HintKind, readonly HomeSource[]>> = {
  files: ["results", "storage"],
  figures: ["done"],
  requests: ["waiting", "agents", "results", "done"],
  tasks: ["waiting", "agents", "results", "done"],
  agents: ["agents", "waiting", "results", "feed"],
  feed: ["feed", "seen"],
  tenant: ["waiting", "results", "feed"],
};

const templateIds: Readonly<Record<string, string>> = {
  balanced: "balanced",
  decide: "decide",
  lead_goals: "lead",
  run_agents: "run",
  follow_along: "follow",
};
const templateKeys = Object.fromEntries(
  Object.entries(templateIds).map(([key, id]) => [id, key]),
);
const addedPrefix = "added-";
const sizes = { s: "S", m: "M", l: "L" } as const;
const savedSizes = { S: "s", M: "m", L: "l" } as const;
const openKinds: Readonly<Record<string, string>> = {
  task: "task",
  task_live: "live_view",
  goal: "goal",
  goal_live: "live_view",
  knowledge: "entry",
  file: "file",
  request: "request",
  agent: "agent",
  space: "space",
};
const saveFailed = "The Home layout was not saved.";

type Editing = {
  base: HomeLayoutAnswer;
  /** The template the draft came from, saved with it. */
  template: string;
  draft: HomeWidgetAnswer[];
  /** A template or a reset replaced every widget, so nothing is merged into the draft. */
  replaced: boolean;
  layoutChanged: boolean;
};

export interface HomeClientProps {
  namespace: {
    id: string;
    slug: string;
    personId?: string;
    permissions: readonly string[];
  };
  webBase: string;
  firstName: string;
  firstVisit: boolean;
  setupLine: boolean;
  attention: "waiting" | "changes";
  canAnswer: boolean;
  mode: HomeMode;
  layout: HomeLayoutAnswer;
  templates: Home["templates"];
  /** Home's data before any source answers; a new one for each server render. */
  data: HomeSecondaryData;
  personalUpdates?: readonly PersonalUpdate[];
  /** Every space the person is in, archived ones too. */
  knownSpaces: readonly string[];
  canBrowseSpaces: boolean;
  /** The admin a person in no space is told to ask. */
  owner?: { name: string; username: string };
  /** The card that connects the reader's AI, or its next step, where Home offers it. */
  connect?: Connect;
  /** A read behind the card failed, so this render can't say whether it shows. */
  connectUnread?: boolean;
  /** The Host's banner, such as a waiting invitation. */
  inboxBanner?: ReactNode;
  /** The lost-access banner when redirected from a removed or deleted organization. */
  lostAccess?: { message?: string };
  /** The Host's content below a personal Home with no card. */
  homeEmpty?: ReactNode;
  /** Resolved upkeep slot shown inside Edit layout. */
  homeUpkeep?: ReactNode;
  /** The server's line under the Connect your AI card. */
  inboxEmpty?: ReactNode;
}

function same(a: HomeWidgetAnswer, b: HomeWidgetAnswer): boolean {
  return (
    a.size === b.size && JSON.stringify(a.filters) === JSON.stringify(b.filters)
  );
}

// Saved filter names the view calls something else.
const viewFilterKeys: Readonly<Record<string, string>> = {
  status: "state",
  goals_or_requests: "kind",
  goals_or_results: "kind",
  waiting_on_you_or_you_can_also_decide: "reviewer",
};

/** A saved widget's filters other than spaces, as the view's menus hold them. */
function savedPreferences(
  widgets: readonly HomeWidgetAnswer[],
): Record<string, Preferences> {
  return Object.fromEntries(
    widgets.flatMap(({ id, kind, filters }) => {
      const entries = Object.entries(filters).flatMap(([key, [value]]) => {
        if (key === "spaces" || value === undefined) return [];
        // Since you looked numbers its kinds of change in drawing order.
        const chosen =
          kind === "since_you_looked" && key === "kind"
            ? String(changeKinds.indexOf(value))
            : value;
        return [[viewFilterKeys[key] ?? key, chosen]];
      });
      const preferences = {
        order: "default",
        filters: Object.fromEntries(entries) as Record<string, string>,
      };
      return entries.length ? [[id, preferences]] : [];
    }),
  );
}

/** Takes out of a widget's filter the spaces the saved layout no longer has there. */
function withoutRemovedSpaces(
  item: HomeWidgetAnswer,
  before: readonly HomeWidgetAnswer[],
  current: readonly HomeWidgetAnswer[],
): HomeWidgetAnswer[] {
  const old = before.find(({ id }) => id === item.id)?.filters.spaces;
  const now = current.find(({ id }) => id === item.id)?.filters.spaces ?? [];
  const spaces = item.filters.spaces;
  if (!old || !spaces) return [item];
  const kept = spaces.filter((id) => !old.includes(id) || now.includes(id));
  if (kept.length === spaces.length) return [item];
  // An emptied filter would read as every space, so the widget goes, as on the server.
  return kept.length
    ? [{ ...item, filters: { ...item.filters, spaces: kept } }]
    : [];
}

function viewItem(saved: HomeWidgetAnswer, id: string): LayoutItem {
  const scope = saved.filters.spaces;
  return {
    id,
    kind: homeWidgets[saved.kind]?.view ?? saved.kind,
    size: sizes[saved.size],
    subjectSpaceId: saved.from_space ?? undefined,
    ...(scope?.length ? { scope, space: scope[0] } : {}),
  };
}

function savedItem(
  item: LayoutItem,
  saved: HomeWidgetAnswer,
): HomeWidgetAnswer {
  const filters = { ...saved.filters };
  const scope = item.scope ?? (item.space ? [item.space] : []);
  if (scope.length) filters.spaces = [...scope];
  else delete filters.spaces;
  return { ...saved, size: savedSizes[item.size], filters };
}

export function HomeClient({
  namespace,
  webBase,
  firstName,
  firstVisit,
  setupLine,
  attention,
  canAnswer,
  mode,
  layout,
  templates,
  data,
  personalUpdates,
  knownSpaces,
  canBrowseSpaces,
  owner,
  connect,
  connectUnread,
  inboxBanner,
  lostAccess,
  homeUpkeep,
  homeEmpty,
  inboxEmpty,
}: HomeClientProps) {
  const t = useTranslations();
  const decisions = useDecisionOutcomes(namespace.id);
  const locale = useLocale();
  const timeZone = useTimeZone();
  const registerPageHints = useContext(CurrentPageHints);
  const frameContext = useContext(FrameContext);
  if (!frameContext) {
    throw new Error("HomeClient requires FrameContext from FrameRoute.");
  }
  const { frame } = frameContext;
  const phone = usePhone();
  const router = useRouter();
  const [saved, setSaved] = useState(layout);
  const [served, setServed] = useState(layout);
  const [editing, setEditing] = useState<Editing>();
  const [saveError, setSaveError] = useState<string>();
  const [layoutChanged, setLayoutChanged] = useState(false);
  const [hasPendingRetry, setHasPendingRetry] = useState(false);
  // Remembers removed cards while the list stays open so re-enabling restores size/scope/position.
  const removedRef = useRef<Map<string, { widget: HomeWidgetAnswer }>>(
    new Map(),
  );
  const [rowIds, setRowIds] = useState<ReadonlyMap<string, string>>(new Map());
  const rowId = ({ id }: HomeWidgetAnswer) => rowIds.get(id) ?? id;
  const inFlightSave = useRef(false);
  const inFlightDraft = useRef<{
    widgets: readonly HomeWidgetAnswer[];
    pins?: readonly string[];
    template?: string;
    replaced?: boolean;
  } | null>(null);
  const latestBaseRef = useRef(layout);
  const pendingSave = useRef<{
    widgets: readonly HomeWidgetAnswer[];
    pins?: readonly string[];
    template?: string;
    replaced?: boolean;
  } | null>(null);
  const holdMove = useContext(HoldMove);
  const editingLayout = editing !== undefined;
  useEffect(
    () => (editingLayout ? holdMove() : undefined),
    [editingLayout, holdMove],
  );
  const [showSetup, setShowSetup] = useState(setupLine);
  const [stepsOpen, setStepsOpen] = useState(false);
  const [held, setHeld] = useState({ connect, inboxEmpty });
  // A failed read, or an arrival while its steps are open, must not take the card away.
  if (
    connect
      ? held.connect !== connect
      : held.connect && !connectUnread && !stepsOpen
  )
    setHeld({ connect, inboxEmpty });
  const [hadCard, setHadCard] = useState(() => connect?.state.kind === "card");
  if (!hadCard && held.connect?.state.kind === "card") setHadCard(true);
  const start =
    mode !== "ready" || hadCard || held.connect?.state.kind === "next"
      ? held.connect
      : undefined;
  if (served !== layout) {
    setServed(layout);
    if (layout.revision > saved.revision) setSaved(layout);
  }

  /** What the browser reads now: Edit layout previews and adds widgets not yet on Home. */
  function wantedSources(): Set<HomeSource> {
    if (mode !== "ready") return new Set();
    if (editing) return homeSources(frame.released);
    const codes = saved.widgets.map(({ kind }) => kind);
    return neededSources(codes, attention === "changes", frame.released);
  }

  function sourceAddress(source: HomeSource): string {
    const address = new URL(
      "web/home-data",
      new URL(webBase.replace(/\/?$/u, "/")),
    );
    address.searchParams.set("namespace", namespace.id);
    address.searchParams.set("source", source);
    // Follow along counts every goal, not only the reader's.
    if (source === "done" && saved.template === "follow_along")
      address.searchParams.set("goals", "all");
    if (source === "storage" && !editing) {
      const spaces = saved.widgets.flatMap(({ kind, from_space }) =>
        kind === "storage" && from_space ? [from_space] : [],
      );
      if (spaces.length)
        address.searchParams.set("spaces", [...new Set(spaces)].join(","));
    }
    return address.href;
  }

  const [refreshingRequest, setRefreshingRequest] = useState<{
    id: string;
    after: number;
  }>();
  const answerFeedAfter = useRef<number | undefined>(undefined);
  const {
    answers,
    unanswered,
    revisions,
    targetRevision,
    refresh,
    reread,
    rereadAll,
  } = useSources<HomeAnswers>(
    new Map(
      [...wantedSources()].map((source) => [source, sourceAddress(source)]),
    ),
    `${locale} ${timeZone ?? "UTC"}`,
  );
  // Let the answer's server refresh finish before asking for indexed activity.
  const onAnswerRefresh = useEffectEvent(() => {
    if (
      answerFeedAfter.current === undefined ||
      answerFeedAfter.current === data.asOf
    )
      return;
    answerFeedAfter.current = undefined;
    reread(["feed"]);
  });
  useEffect(() => {
    onAnswerRefresh();
  }, [data.asOf]);
  const onHint = useEffectEvent(({ kind }: PageHint) => {
    if (kind === "members" || kind === "spaces") {
      rereadAll();
      return false;
    }
    const sources = homeHintSources[kind];
    if (sources) reread(sources);
    return kind === "agents";
  });
  const onResync = useEffectEvent(() => {
    rereadAll();
  });
  useLayoutEffect(() => {
    if (mode !== "ready") return;
    return registerPageHints?.({
      onHint: (hint) => onHint(hint),
      onResync: () => {
        onResync();
      },
    });
  }, [mode, registerPageHints]);
  const waitingTarget = targetRevision("waiting");
  const waitingTargetRef = useRef(waitingTarget);
  useLayoutEffect(() => {
    waitingTargetRef.current = waitingTarget;
  }, [waitingTarget]);
  const waitingRevision = revisions.waiting;
  if (
    refreshingRequest &&
    waitingRevision !== undefined &&
    waitingRevision > refreshingRequest.after
  ) {
    setRefreshingRequest(undefined);
  }
  const latestResults = answers.results?.rows.map((row) => ({
    ...row,
    preview: buildTilePreview({
      entry: row.tilePreview,
      previewsReleased: answers.results?.previewsReleased ?? false,
      kind: row.fileKindRaw,
      name: row.fileName,
      size: row.fileSize,
      webBase,
      namespaceId: namespace.id,
      renderedPx: 220,
      sizes: "220px",
      legacyCover: {
        kind:
          row.fileKindRaw === "link"
            ? ("link" as const)
            : fileNameKind(row.fileName),
      },
    }),
  }));
  const reads = joinHome(data, { ...answers, results: latestResults });
  const storage = useHomeStorage(namespace, reads.storage, phone, () => {
    reread(["storage"]);
  });

  const offered = (kind: WidgetKind) => homeWidgetServed(kind, frame.released);
  const drawn = (widgets: readonly HomeWidgetAnswer[]) =>
    widgets.filter(({ kind }) => {
      const view = homeWidgets[kind]?.view;
      return view !== undefined && offered(view);
    });

  /** Puts the view's items back among the widgets it doesn't draw, which keep their places. */
  function merge(
    all: readonly HomeWidgetAnswer[],
    items: readonly LayoutItem[],
  ): HomeWidgetAnswer[] {
    const shown = new Set(drawn(all).map(rowId));
    const byId = new Map(all.map((widget) => [rowId(widget), widget]));
    const next = items.flatMap((item) => {
      const widget = byId.get(item.id);
      return widget && shown.has(item.id) ? [savedItem(item, widget)] : [];
    });
    const merged = all.flatMap((widget) =>
      shown.has(rowId(widget)) ? next.splice(0, 1) : [widget],
    );
    return [...merged, ...next];
  }

  function viewLayout(
    answer: HomeLayoutAnswer,
    widgets: readonly HomeWidgetAnswer[] = answer.widgets,
  ): HomeLayout {
    return {
      id: templateIds[answer.template] ?? "balanced",
      items: drawn(widgets).map((widget) => viewItem(widget, rowId(widget))),
      pinIds: answer.pins.map(({ id }) => id),
      revision: answer.revision,
      ...(firstVisit ? { trackTemplate: "first" } : {}),
    };
  }

  /** Keeps the newer layout, so a late answer never replaces what a later write made. */
  function keep(current: HomeLayoutAnswer) {
    setSaved((old) => (current.revision >= old.revision ? current : old));
  }

  function adopt(current: HomeLayoutAnswer) {
    keep(current);
    setEditing((old) => {
      if (!old) return old;
      if (old.replaced) return { ...old, base: current };
      const before = old.base.widgets;
      const merged = rebase(before, old.draft, current.widgets, same);
      return {
        ...old,
        base: current,
        template:
          old.template === old.base.template ? current.template : old.template,
        draft: merged.flatMap((item) =>
          withoutRemovedSpaces(item, before, current.widgets),
        ),
      };
    });
  }

  function added(
    code: string,
    size: HomeWidgetAnswer["size"],
    index: number,
    filters: HomeWidgetAnswer["filters"] = {},
  ): HomeWidgetAnswer {
    const id = `${addedPrefix}${String(index)}-${crypto.randomUUID()}`;
    return { id, kind: code, size, from_space: null, filters };
  }

  /** Puts a template's widgets in the draft and queues the instant save. */
  function applyTemplate(key: string) {
    const chosen = templates.find((template) => template.key === key);
    if (!chosen) return;
    const nextDraft = chosen.widgets.map(({ kind, size }, index) =>
      added(kind, size, index),
    );
    removedRef.current.clear();
    setEditing(
      (old) =>
        old && {
          ...old,
          template: key,
          replaced: true,
          draft: nextDraft,
        },
    );
    enqueueSave({
      widgets: nextDraft,
      template: key,
      replaced: true,
    });
  }

  async function save(
    base: HomeLayoutAnswer,
    widgets: readonly HomeWidgetAnswer[],
    template?: string,
    pins?: readonly string[],
  ): Promise<HomeWriteResult> {
    return saveHomeAction({
      namespace: namespace.id,
      revision: base.revision,
      template: template === base.template ? undefined : template,
      // A widget added in this edit has no ID until the save creates it.
      widgets: widgets.map(({ id, kind, size, from_space, filters }) => ({
        ...(id.startsWith(addedPrefix) ? { kind } : { id }),
        size,
        from_space,
        filters,
      })),
      pins: pins ? [...pins] : base.pins.map(({ id }) => id),
    });
  }

  function enqueueSave(next: {
    widgets: readonly HomeWidgetAnswer[];
    pins?: readonly string[];
    template?: string;
    replaced?: boolean;
  }) {
    pendingSave.current = next;
    setHasPendingRetry(true);
    setSaveError(undefined);
    void flushSaveQueue();
  }

  const readPending = () => pendingSave.current;

  /** Replaces temporary `added-*` IDs in a queued write with the real UUIDs just returned by the server. */
  function resolvedIds(
    previousDraft: readonly HomeWidgetAnswer[],
    served: readonly HomeWidgetAnswer[],
  ) {
    const usedServed = new Set<string>();
    const tempToReal = new Map<string, string>();
    for (const item of previousDraft) {
      if (!item.id.startsWith(addedPrefix)) continue;
      const match = served.find(
        (candidate) =>
          candidate.kind === item.kind &&
          candidate.from_space === item.from_space &&
          !usedServed.has(candidate.id) &&
          !previousDraft.some((other) => other.id === candidate.id),
      );
      if (match) {
        usedServed.add(match.id);
        tempToReal.set(item.id, match.id);
      }
    }
    return tempToReal;
  }

  function reconcileIds(
    queued: readonly HomeWidgetAnswer[],
    tempToReal: ReadonlyMap<string, string>,
  ) {
    return queued.map((item) => {
      const real = tempToReal.get(item.id);
      return real ? { ...item, id: real } : item;
    });
  }

  async function flushSaveQueue() {
    if (inFlightSave.current) return;
    inFlightSave.current = true;
    try {
      while (pendingSave.current) {
        const next = pendingSave.current;
        pendingSave.current = null;
        inFlightDraft.current = next;
        let result: HomeWriteResult;
        try {
          result = await save(
            latestBaseRef.current,
            next.widgets,
            next.template,
            next.pins,
          );
        } catch {
          pendingSave.current ??= next;
          inFlightDraft.current = null;
          setHasPendingRetry(true);
          setSaveError(t("web.shell.home.saveError"));
          break;
        }
        inFlightDraft.current = null;
        const answer = "home" in result ? result.home.layout : null;
        if (result.ok && answer) {
          latestBaseRef.current = answer;
          keep(answer);
          const queued = readPending();
          const hasMore = queued !== null;
          const ids = resolvedIds(next.widgets, answer.widgets);
          if (ids.size) {
            setRowIds((current) => {
              const updated = new Map(current);
              for (const [temporary, real] of ids)
                updated.set(real, current.get(temporary) ?? temporary);
              return updated;
            });
          }
          if (queued) {
            pendingSave.current = {
              ...queued,
              widgets: reconcileIds(queued.widgets, ids),
            };
          }
          setEditing((old) =>
            old
              ? hasMore
                ? {
                    ...old,
                    base: answer,
                    draft: reconcileIds(old.draft, ids),
                    layoutChanged: false,
                  }
                : {
                    ...old,
                    base: answer,
                    draft: answer.widgets,
                    replaced: false,
                    layoutChanged: false,
                  }
              : old,
          );
          if (!hasMore) {
            setHasPendingRetry(false);
            setSaveError(undefined);
            setLayoutChanged(false);
          }
          continue;
        }
        if (!result.ok && result.code === "changed" && answer) {
          latestBaseRef.current = answer;
          keep(answer);
          removedRef.current.clear();
          pendingSave.current = null;
          setHasPendingRetry(false);
          setSaveError(undefined);
          setLayoutChanged(true);
          // Replace the draft completely with the served layout so stale edits can never overwrite the other device.
          setEditing(
            (old) =>
              old && {
                ...old,
                base: answer,
                template: answer.template,
                draft: [...answer.widgets],
                replaced: false,
                layoutChanged: true,
              },
          );
          break;
        }
        if (!result.ok && result.code === "limit") {
          setHasPendingRetry(false);
          setSaveError(t("web.shell.home.tooMany", { limit: homeWidgetLimit }));
          break;
        }
        pendingSave.current ??= next;
        setHasPendingRetry(true);
        setSaveError(t("web.shell.home.saveError"));
        break;
      }
    } finally {
      inFlightSave.current = false;
      inFlightDraft.current = null;
    }
  }

  const edit: HomeEdit | undefined = editing && {
    layout: viewLayout(
      { ...editing.base, template: editing.template },
      editing.draft,
    ),
    itemCount: editing.draft.length,
    layoutChanged: editing.layoutChanged || layoutChanged,
    saveError,
    onRetrySave:
      hasPendingRetry && saveError
        ? () => {
            setSaveError(undefined);
            void flushSaveQueue();
          }
        : undefined,
    onItemsChange: (items) => {
      const next = merge(editing.draft, items);
      const nextIds = new Set(next.map(({ id }) => id));
      editing.draft.forEach((widget) => {
        if (!nextIds.has(widget.id))
          removedRef.current.set(rowId(widget), { widget });
      });
      setEditing((old) => old && { ...old, draft: next });
      enqueueSave({ widgets: next, template: editing.template });
      return true;
    },
    onSave: async (next) => {
      const result = await save(
        editing.base,
        merge(editing.draft, next.items),
        editing.template,
        next.pinIds,
      );
      const current = "home" in result ? result.home.layout : null;
      if (result.ok && current) {
        removedRef.current.clear();
        latestBaseRef.current = current;
        keep(current);
        setEditing(undefined);
        return { current: viewLayout(current) };
      }
      if (!result.ok && result.code === "changed") {
        const servedLayout = result.home.layout ?? editing.base;
        latestBaseRef.current = servedLayout;
        adopt(servedLayout);
        setEditing((old) => old && { ...old, layoutChanged: true });
        return false;
      }
      if (!result.ok && result.code === "limit")
        throw new SaveRefused(
          t("web.shell.home.tooMany", { limit: homeWidgetLimit }),
        );
      throw new Error(saveFailed);
    },
    onCancel: () => {
      // Keep any pending/failed write alive across closing so reopening shows the real draft.
      setEditing(undefined);
      removedRef.current.clear();
    },
    onReset: () => {
      applyTemplate(editing.template);
    },
    onAdd: (kind, spaceId, restore) => {
      const code = homeWidgetCode(kind);
      if (!code || !widgetKind(kind)) return false;
      const remembered = restore && removedRef.current.get(restore.id);
      if (restore && !remembered) return false;
      if (kind === "storage" && !spaceId && !remembered) return false;
      const draft = [...editing.draft];
      const widget = added(
        code,
        remembered?.widget.size ?? "m",
        draft.length,
        remembered?.widget.filters ??
          (spaceId && takesSpaces(kind) ? { spaces: [spaceId] } : {}),
      );
      if (restore && remembered) {
        removedRef.current.delete(restore.id);
        setRowIds((current) => new Map(current).set(widget.id, restore.id));
        const before = drawn(draft)[restore.index];
        draft.splice(before ? draft.indexOf(before) : draft.length, 0, {
          ...widget,
          from_space: remembered.widget.from_space,
        });
      } else
        draft.push({
          ...widget,
          from_space: kind === "storage" ? (spaceId ?? null) : null,
        });
      setEditing((old) => (old ? { ...old, draft } : old));
      enqueueSave({ widgets: draft, template: editing.template });
      return true;
    },
  };

  const known = new Set(knownSpaces);
  /** Widgets limited only to spaces the person has left. */
  const leftItems = new Set(
    (editing?.draft ?? saved.widgets)
      .filter(({ from_space, filters }) => {
        const limited = from_space ? [from_space] : (filters.spaces ?? []);
        return limited.length > 0 && !limited.some((id) => known.has(id));
      })
      .map(rowId),
  );
  const namespaceHref =
    basedRouteHref(webBase, "namespace", { namespace: namespace.slug }) ??
    webBase;

  const widgetStates: Partial<Record<WidgetKind, HomeWidgetStatus>> = {};
  for (const { view, source } of Object.values(homeWidgets)) {
    const state = source && unanswered[source];
    if (state) widgetStates[view] = { state };
  }

  /** What an address opens, for links into this server's web only. */
  function openedKind(href: string, base: URL) {
    const address = URL.parse(href, base);
    if (
      address?.origin !== base.origin ||
      !address.pathname.startsWith(base.pathname)
    )
      return undefined;
    if (address.searchParams.has("request")) return "request";
    const route = matchRoute(
      "/" + address.pathname.slice(base.pathname.length),
    );
    return route ? openKinds[route.id] : undefined;
  }

  function open(href: string) {
    const base = new URL(webBase.replace(/\/?$/u, "/"));
    const kind = openedKind(href, base);
    if (kind)
      void fetch(new URL("web/home-opens", base), {
        method: "POST",
        keepalive: true,
        headers: {
          "Content-Type": "application/json",
          "X-Lorebay-Request": "1",
        },
        body: JSON.stringify({ namespace: namespace.id, kind }),
      }).catch(() => undefined);
    frame.onNavigate(href);
  }

  const [lostClosed, setLostClosed] = useState(false);
  const lostBanner = lostAccess ? (
    <LostAccessBanner
      message={lostAccess.message}
      onDismiss={() => {
        setLostClosed(true);
      }}
    />
  ) : null;
  const hasOpenBanner =
    Boolean(inboxBanner) || Boolean(lostAccess && !lostClosed);
  const combinedBanner =
    lostBanner && inboxBanner ? (
      <>
        {lostBanner}
        {inboxBanner}
      </>
    ) : (
      (lostBanner ?? inboxBanner)
    );

  function connectCard(presentation?: {
    title: ReactNode;
    description: ReactNode;
    phone: boolean;
  }) {
    return (
      start && (
        <ConnectAi
          data={start}
          webBase={webBase}
          released={frame.released}
          restrictedTo={frame.restrictedTo}
          phone={presentation?.phone ?? phone}
          solo={presentation !== undefined}
          headingLevel={presentation ? 1 : undefined}
          title={presentation?.title}
          description={presentation?.description}
          route="home"
          line={held.inboxEmpty}
          onSteps={setStepsOpen}
          secondary={
            hasOpenBanner || (mode === "ready" && reads.queue.length > 0)
          }
        />
      )
    );
  }

  return (
    <HomePageView
      frame={frame}
      canStart
      embedded
      webBase={webBase}
      namespaceId={namespace.id}
      navigation={{
        namespace: namespace.slug,
        namespaceId: namespace.id,
        permissions: new Set(namespace.permissions),
        spaces: frame.spaces,
        released: frame.released,
        restrictedTo: frame.restrictedTo,
      }}
      phone={phone}
      mode={mode}
      inboxBanner={combinedBanner}
      hasBanner={hasOpenBanner}
      homeUpkeep={homeUpkeep}
      layoutChanged={!editing && layoutChanged}
      saveError={!editing ? saveError : undefined}
      onRetrySave={
        !editing && hasPendingRetry && saveError
          ? () => {
              setSaveError(undefined);
              void flushSaveQueue();
            }
          : undefined
      }
      homeEmpty={homeEmpty}
      emptyCard={connectCard()}
      firstSteps={
        start &&
        (start.state.kind === "card" || start.state.kind === "next") &&
        attention !== "changes"
          ? connectCard
          : undefined
      }
      personal={{
        state: "ready",
        updates: personalUpdates,
        onCreateSpace: () => {
          router.push(namespaceHref);
        },
      }}
      canBrowseSpaces={canBrowseSpaces}
      spaceOwner={
        owner && {
          name: owner.name,
          href:
            basedRouteHref(webBase, "member", {
              namespace: namespace.slug,
              username: owner.username,
            }) ?? namespaceHref,
        }
      }
      leftItems={leftItems}
      firstName={firstName}
      firstVisit={firstVisit}
      attention={attention}
      canAnswer={canAnswer}
      canEdit
      offered={offered}
      layout={viewLayout(saved)}
      savedPreferences={savedPreferences(
        (editing?.draft ?? saved.widgets).map((widget) => ({
          ...widget,
          id: rowId(widget),
        })),
      )}
      edit={edit}
      onStartEdit={() => {
        const latestPending = pendingSave.current ?? inFlightDraft.current;
        if (latestPending) {
          setEditing({
            base: latestBaseRef.current,
            template: latestPending.template ?? latestBaseRef.current.template,
            draft: [...latestPending.widgets],
            replaced: Boolean(latestPending.replaced),
            layoutChanged,
          });
          return;
        }
        latestBaseRef.current = saved;
        removedRef.current.clear();
        setSaveError(undefined);
        setLayoutChanged(false);
        setEditing({
          base: saved,
          template: saved.template,
          draft: [...saved.widgets],
          replaced: false,
          layoutChanged: false,
        });
      }}
      onTemplateChange={(id) => {
        const template = templateKeys[id];
        if (!template) return;
        if (editing) {
          applyTemplate(template);
          return;
        }
        return changeHomeTemplateAction({
          namespace: namespace.id,
          template,
        }).then((result) => {
          if (result.ok && result.home.layout) {
            keep(result.home.layout);
            return;
          }
          router.refresh();
          throw new Error(saveFailed);
        });
      }}
      onLayoutChange={async (next) => {
        const result = await save(
          saved,
          merge(saved.widgets, next.items),
          undefined,
          next.pinIds,
        );
        const current = "home" in result ? result.home.layout : null;
        if (!current) throw new Error(saveFailed);
        keep(current);
        // A thrown refusal is what tells the person to try again.
        if (!result.ok) throw new Error(saveFailed);
        return { current: viewLayout(current) };
      }}
      onOpenAddress={open}
      onRetryWidget={(kind) => {
        const source = homeWidgets[homeWidgetCode(kind) ?? ""]?.source;
        if (source) reread([source]);
      }}
      widgetStates={widgetStates}
      notices={{ setup: showSetup }}
      onDismissNotice={(notice) => {
        if (notice !== "setup") return;
        setShowSetup(false);
        void dismissHomeSetupAction({ namespace: namespace.id });
      }}
      spaces={frame.spaces}
      queue={{
        requests: reads.queue,
        total: reads.waitingTotal,
        decisionNotes: decisions.notes,
        refreshing: refreshingRequest
          ? new Set([...decisions.lost, refreshingRequest.id])
          : decisions.lost,
        onAnswer: async (request, _label, _held, optionId) => {
          const version = request.answerVersion;
          if (version === undefined || optionId === undefined) {
            throw new SaveRefused(
              request.heldSpaceDetail ?? t("web.shell.home.saveError"),
            );
          }
          const idempotencyKey = newIdempotencyKey();
          const result = await decisions.run(request.id, idempotencyKey, () =>
            answerRequestAction({
              namespace: namespace.id,
              space: request.target.spaceId,
              request: request.id,
              version,
              option: optionId,
              idempotencyKey,
            }),
          );
          if (!result) {
            reread(["waiting", "agents"]);
            return false;
          }
          if (result !== "accepted" && !result.ok) {
            reread(["waiting", "agents"]);
            throw new SaveRefused(
              result.detail ?? t("web.shell.home.saveError"),
            );
          }
          setRefreshingRequest({
            id: request.id,
            after: waitingTargetRef.current,
          });
          reread(["waiting", "agents"]);
          if (!isReleased("live", frame.released))
            answerFeedAfter.current = data.asOf;
          refresh();
          return true;
        },
      }}
      goals={[]}
      currentGoals={[]}
      agents={reads.agents}
      contributors={reads.contributors}
      changes={reads.changes}
      widgets={{
        ...reads.widgets,
        storage: { ...reads.widgets.storage, spaces: storage.spaces },
      }}
      trimDialog={storage.dialog}
    />
  );
}
