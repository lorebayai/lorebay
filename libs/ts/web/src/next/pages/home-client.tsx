"use client";

import { useRouter } from "next/navigation";
import { useContext, useState, useTransition } from "react";

import type { HomeLayoutAnswer, HomeWidgetAnswer } from "../../api/home";
import { matchRoute } from "../../routes";
import { FrameContext } from "../../shell/frame-context";
import { rebase } from "../../shell/layout-rebase";
import {
  widgetKind,
  type WidgetKind,
} from "../../views/home/home-page/catalog";
import type { LayoutItem } from "../../views/home/home-page/edit";
import { HomePageView } from "../../views/home/home-page/home-page-view";
import type {
  HomeEdit,
  HomeLayout,
  HomeMode,
  HomePanel,
  HomeWidgetStatus,
} from "../../views/home/home-page/model";
import type { PersonalUpdate } from "../../views/home/personal-namespace/personal-namespace-model";
import { basedRouteHref } from "../../shell/route-navigation";
import { requestHref } from "../../views/spaces/requests/request";
import { homeWidgetCode, homeWidgetServed, homeWidgets } from "../../widgets";
import {
  changeHomeTemplateAction,
  dismissHomeSetupAction,
  restoreHomeAction,
  saveHomeAction,
  type HomeWriteResult,
} from "../actions/home";
import type { HomeReads } from "./home-data";
import { usePhone } from "./use-phone";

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
  draft: HomeWidgetAnswer[];
  panel: HomePanel;
  layoutChanged: boolean;
};

export interface HomeClientProps {
  namespace: { id: string; slug: string; permissions: readonly string[] };
  webBase: string;
  firstName: string;
  firstVisit: boolean;
  setupLine: boolean;
  attention: "waiting" | "changes";
  canAnswer: boolean;
  mode: HomeMode;
  layout: HomeLayoutAnswer;
  reads: HomeReads;
  personalUpdates?: readonly PersonalUpdate[];
  /** Every space the person is in, archived ones too. */
  knownSpaces: readonly string[];
  canBrowseSpaces: boolean;
  /** The admin a person in no space is told to ask. */
  owner?: string;
}

function same(a: HomeWidgetAnswer, b: HomeWidgetAnswer): boolean {
  return (
    a.size === b.size && JSON.stringify(a.filters) === JSON.stringify(b.filters)
  );
}

function viewItem(saved: HomeWidgetAnswer): LayoutItem {
  const scope = saved.filters.spaces;
  return {
    id: saved.id,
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
  reads,
  personalUpdates,
  knownSpaces,
  canBrowseSpaces,
  owner,
}: HomeClientProps) {
  const frameContext = useContext(FrameContext);
  if (!frameContext) {
    throw new Error("HomeClient requires FrameContext from FrameRoute.");
  }
  const { frame } = frameContext;
  const phone = usePhone();
  const router = useRouter();
  const [, startRefresh] = useTransition();
  const [saved, setSaved] = useState(layout);
  const [served, setServed] = useState(layout);
  const [editing, setEditing] = useState<Editing>();
  const [showSetup, setShowSetup] = useState(setupLine);
  if (served !== layout) {
    setServed(layout);
    if (layout.revision > saved.revision) setSaved(layout);
  }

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
    const shown = new Set(drawn(all).map(({ id }) => id));
    const byId = new Map(all.map((widget) => [widget.id, widget]));
    const next = items.flatMap((item) => {
      const widget = byId.get(item.id);
      return widget && shown.has(item.id) ? [savedItem(item, widget)] : [];
    });
    const merged = all.flatMap((widget) =>
      shown.has(widget.id) ? next.splice(0, 1) : [widget],
    );
    return [...merged, ...next];
  }

  function viewLayout(
    answer: HomeLayoutAnswer,
    widgets: readonly HomeWidgetAnswer[] = answer.widgets,
  ): HomeLayout {
    return {
      id: templateIds[answer.template] ?? "balanced",
      items: drawn(widgets).map(viewItem),
      pinIds: answer.pins.map(({ id }) => id),
      revision: answer.revision,
      ...(firstVisit ? { trackTemplate: "first" } : {}),
    };
  }

  function adopt(current: HomeLayoutAnswer) {
    setSaved(current);
    setEditing(
      (old) =>
        old && {
          ...old,
          base: current,
          draft: rebase(old.base.widgets, old.draft, current.widgets, same),
        },
    );
  }

  /** Takes an answer that replaced the whole layout, such as a template's. */
  function replace(current: HomeLayoutAnswer) {
    setSaved(current);
    setEditing(
      (old) =>
        old && {
          ...old,
          base: current,
          draft: [...current.widgets],
          panel: null,
          layoutChanged: false,
        },
    );
  }

  function settle(
    result: HomeWriteResult,
    apply: (current: HomeLayoutAnswer) => void,
  ) {
    const current = "home" in result ? result.home.layout : null;
    if (result.ok && current) {
      apply(current);
    } else if (!result.ok && current) {
      adopt(current);
      setEditing((old) => old && { ...old, layoutChanged: true });
    } else router.refresh();
  }

  async function save(
    revision: number,
    widgets: readonly HomeWidgetAnswer[],
  ): Promise<HomeWriteResult> {
    return saveHomeAction({
      namespace: namespace.slug,
      revision,
      // A widget added in this edit has no ID until the save creates it.
      widgets: widgets.map(({ id, kind, size, from_space, filters }) => ({
        ...(id.startsWith(addedPrefix) ? { kind } : { id }),
        size,
        from_space,
        filters,
      })),
      pins: saved.pins.map(({ id }) => id),
    });
  }

  const edit: HomeEdit | undefined = editing && {
    layout: viewLayout(editing.base, editing.draft),
    panel: editing.panel,
    layoutChanged: editing.layoutChanged,
    onItemsChange: (items) => {
      setEditing((old) => old && { ...old, draft: merge(old.draft, items) });
      return true;
    },
    onSave: async (next) => {
      const result = await save(
        editing.base.revision,
        merge(editing.draft, next.items),
      );
      const current = "home" in result ? result.home.layout : null;
      if (result.ok && current) {
        setSaved(current);
        setEditing(undefined);
        return { current: viewLayout(current) };
      }
      if (!current) throw new Error(saveFailed);
      settle(result, adopt);
      return false;
    },
    onCancel: () => {
      setEditing(undefined);
    },
    onReset: () => {
      void restoreHomeAction({ namespace: namespace.slug }).then((result) => {
        settle(result, replace);
      });
    },
    onPanelChange: (panel) => {
      setEditing((old) => old && { ...old, panel });
    },
    onAdd: (kind, spaceId) => {
      const code = homeWidgetCode(kind);
      if (!code || !widgetKind(kind)) return false;
      setEditing((old) => {
        if (!old) return old;
        const added: HomeWidgetAnswer = {
          id: `${addedPrefix}${String(old.draft.length)}-${String(Date.now())}`,
          kind: code,
          size: "s",
          from_space: null,
          filters: spaceId ? { spaces: [spaceId] } : {},
        };
        return { ...old, draft: [...old.draft, added] };
      });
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
      .map(({ id }) => id),
  );
  const namespaceHref =
    basedRouteHref(webBase, "namespace", { namespace: namespace.slug }) ??
    webBase;

  const widgetStates: Partial<Record<WidgetKind, HomeWidgetStatus>> = {};
  for (const { view, source } of Object.values(homeWidgets))
    if (source && reads.failed.includes(source))
      widgetStates[view] = { state: "failed" };

  function retry() {
    startRefresh(() => {
      router.refresh();
    });
  }

  function open(href: string) {
    const address = URL.parse(href, webBase);
    const route =
      address &&
      matchRoute(
        "/" + address.pathname.slice(new URL(webBase).pathname.length),
      );
    const kind = address?.searchParams.has("request")
      ? "request"
      : route && openKinds[route.id];
    if (kind)
      void fetch(new URL("web/home-opens", webBase), {
        method: "POST",
        keepalive: true,
        headers: {
          "Content-Type": "application/json",
          "X-Lorebay-Request": "1",
        },
        body: JSON.stringify({ namespace: namespace.slug, kind }),
      }).catch(() => undefined);
    frame.onNavigate(href);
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
        permissions: new Set(namespace.permissions),
        spaces: frame.spaces,
        released: frame.released,
        restrictedTo: frame.restrictedTo,
      }}
      phone={phone}
      mode={mode}
      personal={{
        state: "ready",
        updates: personalUpdates,
        onCreateSpace: () => {
          router.push(namespaceHref);
        },
      }}
      canBrowseSpaces={canBrowseSpaces}
      spaceOwner={owner ? { name: owner, href: namespaceHref } : undefined}
      leftItems={leftItems}
      firstName={firstName}
      firstVisit={firstVisit}
      attention={attention}
      canAnswer={canAnswer}
      canEdit
      offered={offered}
      layout={viewLayout(saved)}
      edit={edit}
      onStartEdit={(panel) => {
        setEditing({
          base: saved,
          draft: [...saved.widgets],
          panel,
          layoutChanged: false,
        });
      }}
      onTemplateChange={(id) => {
        const template = templateKeys[id];
        if (!template) return;
        void changeHomeTemplateAction({
          namespace: namespace.slug,
          template,
        }).then((result) => {
          settle(result, replace);
        });
      }}
      onLayoutChange={async (next) => {
        const result = await save(
          saved.revision,
          merge(saved.widgets, next.items),
        );
        const current = "home" in result ? result.home.layout : null;
        if (!current) return false;
        setSaved(current);
        // A thrown refusal is what tells the person to try again.
        if (!result.ok) throw new Error(saveFailed);
        return { current: viewLayout(current) };
      }}
      onOpenAddress={open}
      onRefresh={retry}
      onRetryWidget={retry}
      widgetStates={widgetStates}
      notices={{ setup: showSetup }}
      onDismissNotice={(notice) => {
        if (notice !== "setup") return;
        setShowSetup(false);
        void dismissHomeSetupAction({ namespace: namespace.slug });
      }}
      spaces={frame.spaces}
      queue={{
        requests: reads.queue,
        openReview: (request) => {
          const href = requestHref(request);
          if (href) open(href);
        },
      }}
      goals={[]}
      currentGoals={[]}
      agents={reads.agents}
      contributors={reads.contributors}
      changes={reads.changes}
      widgets={reads.widgets}
    />
  );
}
