"use client";

import { sampleCounts } from "./frame";
import { personalSpaceNamespace } from "./personal-space";
import { matchRoute, routePath } from "../routes";
import { FrameWebBase } from "../shell/app-frame";

import { useSampleMe } from "./me-navigation";
import { agentServer, firstSpace, joinTools } from "./people";
import {
  ConnectAiCard,
  ConnectedNextCard,
} from "../views/agents/connect-ai/connect-ai";

import type { WidgetKind } from "../views/home/home-page/catalog";
import { widget, widgetKind } from "../views/home/home-page/catalog";
import type { LayoutItem } from "../views/home/home-page/edit";
import {
  HomePageView,
  type HomePageViewProps,
  type HomeSpaceWidget,
} from "../views/home/home-page/home-page-view";
import {
  homeWidgetLimit,
  type HomeLayout,
  type HomeMode,
  type HomePanel,
  type HomeReceipt,
  type HomeWidgetStatus,
} from "../views/home/home-page/model";
import type { Decisions as KnowledgeDecisions } from "../views/spaces/knowledge/review/review-model";
import type {
  DecisionDetails,
  Request,
} from "../views/spaces/requests/request";
import { mountedStoryFrame, withStorySearch } from "./frame-search";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import { world } from "@lorebay/ui/story-data";
import { ChevronRight } from "lucide-react";
import { useContext, useEffect, useState, type ReactNode } from "react";
import { sampleNavigation, sharedFrame } from "./frame";
import {
  contributors,
  homeKnowledgeReviews,
  initialEdit,
  larkQuestion,
  requests,
  sampleHomeData,
  startLayout,
  type states,
} from "./home";
import css from "./home-story.module.css";
import { HomeTaskReview } from "./home-task-review";
import { InboxStory } from "./inbox-story";
import { decisionVerb } from "./inbox";
import {
  sampleRequestChatHint,
  sampleRequestConnections,
} from "./request-chat";
import { SpaceStoryDestination, SpaceStoryLinks } from "./space-story-route";
import { SpaceStorySession } from "./story-session";
import { taskVerdictReason } from "./space-tasks";
import {
  isSampleDestination,
  SampleRouteScope,
  sampleNavigationAddress,
  sampleRouteAddress,
} from "./sample-destination";

type State = keyof typeof states;
export interface LinkedHome {
  frame: Pick<
    NonNullable<HomePageViewProps["frame"]>,
    | "released"
    | "restrictedTo"
    | "viewer"
    | "counts"
    | "spaces"
    | "spaceId"
    | "section"
    | "namespace"
    | "accountLinks"
    | "appearance"
    | "searchGroups"
    | "settingsNavigation"
  >;
  writable: boolean;
  viewer: boolean;
  queue: HomePageViewProps["queue"];
  changes: HomePageViewProps["changes"];
  widgets: HomePageViewProps["widgets"];
  layout?: HomeLayout;
  spaceWidgets: Readonly<Partial<Record<string, HomeSpaceWidget>>>;
  onLayoutChange: (layout: HomeLayout) => void;
  onNavigate: (href: string) => void;
}
interface HomeStoryProps {
  state: State;
  phone?: boolean;
  linked?: LinkedHome;
  webBase?: string;
  homeUpkeep?: ReactNode;
  hostWidget?: Readonly<Record<string, ReactNode>>;
}
type Held = { label: string; until: number; optionId?: string };
type Decisions = {
  held: Readonly<Record<string, Held>>;
  resolved: readonly string[];
  receipt?: HomeReceipt["text"];
  result?: "accepted" | "returned" | "declined";
};

const emptyDecisions: Decisions = { held: {}, resolved: [] };
const hostExample: LayoutItem = {
  id: "host-widget",
  kind: "host-example",
  size: "S",
};
const attentionStates: {
  state: State;
  kind: WidgetKind;
  availability: HomeWidgetStatus;
}[] = [
  { state: "failed", kind: "changes", availability: { state: "failed" } },
  { state: "slow", kind: "changes", availability: { state: "loading" } },
  {
    state: "stale",
    kind: "changes",
    availability: { state: "stale", age: "2 h ago" },
  },
  {
    state: "waiting-failed",
    kind: "waiting",
    availability: { state: "failed" },
  },
  {
    state: "waiting-stale",
    kind: "waiting",
    availability: { state: "stale", age: "2 h ago" },
  },
  { state: "goals-failed", kind: "goals", availability: { state: "failed" } },
  {
    state: "goals-stale",
    kind: "goals",
    availability: { state: "stale", age: "2 h ago" },
  },
];

function storedDecisions(key: string): Decisions {
  try {
    const stored = new URLSearchParams(sessionStorage.getItem(key) ?? "");
    const held: Record<string, Held> = {};
    for (const [field, label] of stored) {
      if (!field.startsWith("pick:")) continue;
      const id = field.slice(5);
      const until = Number(stored.get(`time:${id}`));
      if (Number.isFinite(until) && until > 0)
        held[id] = {
          label,
          until,
          optionId: stored.get(`option:${id}`) ?? undefined,
        };
    }
    const result = stored.get("result");
    return {
      held,
      resolved: stored.getAll("resolved"),
      receipt: stored.get("receipt") ?? undefined,
      result:
        result === "accepted" || result === "returned" || result === "declined"
          ? result
          : undefined,
    };
  } catch {
    return emptyDecisions;
  }
}

function keepDecisions(key: string, next: Decisions) {
  try {
    const stored = new URLSearchParams();
    for (const [id, pick] of Object.entries(next.held)) {
      stored.set(`pick:${id}`, pick.label);
      stored.set(`time:${id}`, String(pick.until));
      if (pick.optionId) stored.set(`option:${id}`, pick.optionId);
    }
    for (const id of next.resolved) stored.append("resolved", id);
    if (next.receipt) stored.set("receipt", next.receipt);
    if (next.result) stored.set("result", next.result);
    sessionStorage.setItem(key, stored.toString());
  } catch {
    return;
  }
}

function readLayout(key: string, fallback: HomeLayout): HomeLayout {
  try {
    const stored = new URLSearchParams(sessionStorage.getItem(key) ?? "");
    const id = stored.get("template");
    if (!id) return fallback;
    const items = stored
      .getAll("widget")
      .slice(0, homeWidgetLimit)
      .flatMap((value) => {
        const fields = new URLSearchParams(value);
        const key = fields.get("id");
        const kind = fields.get("kind");
        const size = fields.get("size");
        if (
          !key ||
          !kind ||
          !widgetKind(kind) ||
          (size !== "S" && size !== "M" && size !== "L")
        )
          return [];
        const scope = fields.getAll("scope");
        return [
          {
            ...widget(kind, size, key),
            scope,
            subjectSpaceId: fields.get("subject") ?? undefined,
          },
        ];
      });
    const track = stored.get("track");
    const trackTemplate =
      track === "first" || track === "setup" ? track : undefined;
    return { id, items, trackTemplate };
  } catch {
    return fallback;
  }
}

function saveLayout(key: string, layout: HomeLayout) {
  try {
    const stored = new URLSearchParams({ template: layout.id });
    if (layout.trackTemplate) stored.set("track", layout.trackTemplate);
    for (const item of layout.items) {
      const fields = new URLSearchParams({
        id: item.id,
        kind: item.kind,
        size: item.size,
      });
      for (const scope of item.scope ?? []) fields.append("scope", scope);
      if (item.subjectSpaceId) fields.set("subject", item.subjectSpaceId);
      stored.append("widget", fields.toString());
    }
    sessionStorage.setItem(key, stored.toString());
  } catch {
    return;
  }
}

function without<T>(values: Readonly<Record<string, T>>, key: string) {
  return Object.fromEntries(
    Object.entries(values).filter(([id]) => id !== key),
  );
}

const personalStates = [
  "personal-empty",
  "connect-ai",
  "invited-personal",
  "invited-connected",
];

function accountMode(state: State): HomeMode {
  if (state === "loading") return "loading";
  if (state === "offline" || state === "offline-populated") return "offline";
  if (
    ["no-space", "ask-owner", "ask-long-name", "connect-ai-org"].includes(state)
  )
    return "no-space";
  if (personalStates.includes(state)) return "personal";
  if (state === "unknown-address") return "unknown";
  if (state === "forbidden-address") return "no-access";
  return "ready";
}

export function HomeStory({
  state,
  phone,
  linked,
  webBase: suppliedBase,
  homeUpkeep,
  hostWidget,
}: HomeStoryProps) {
  const inheritedBase = useContext(FrameWebBase);
  const webBase = suppliedBase ?? inheritedBase;
  return (
    <FrameWebBase.Provider value={webBase}>
      <HomeScenario
        key={`${state}-${String(phone)}-${webBase}`}
        state={state}
        phone={phone}
        linked={linked}
        webBase={webBase}
        homeUpkeep={homeUpkeep}
        hostWidget={hostWidget}
      />
    </FrameWebBase.Provider>
  );
}

function HomeScenario({
  state,
  phone: phoneStory = false,
  linked,
  webBase = "",
  homeUpkeep,
  hostWidget,
}: HomeStoryProps) {
  const routeScope = useContext(SampleRouteScope);
  const [narrow, setNarrow] = useState(
    () => matchMedia("(width <= 699px)").matches,
  );
  useEffect(() => {
    const viewport = matchMedia("(width <= 699px)");
    const resize = () => {
      setNarrow(viewport.matches);
    };
    viewport.addEventListener("change", resize);
    return () => {
      viewport.removeEventListener("change", resize);
    };
  }, []);
  const phone = phoneStory || narrow;
  const [data] = useState(() => sampleHomeData(state));
  const layoutKey = `home-layout:${state}`;
  const [ownLayout, setOwnLayout] = useState(() => {
    const saved = linked ? data.layout : readLayout(layoutKey, data.layout);
    return hostWidget
      ? { ...saved, items: [...saved.items, hostExample] }
      : saved;
  });
  const layout = linked
    ? (linked.layout ?? startLayout(linked.viewer ? "follow" : "balanced"))
    : ownLayout;
  const setLayout = linked?.onLayoutChange ?? setOwnLayout;
  useEffect(() => {
    if (!linked) saveLayout(layoutKey, layout);
  }, [layoutKey, layout, linked]);
  const [draft, setDraft] = useState<HomeLayout>(layout);
  const [editing, setEditing] = useState(initialEdit.includes(state));
  const [panel, setPanel] = useState<HomePanel>(
    state === "templates"
      ? "templates"
      : state === "gallery" || state === "limit"
        ? "gallery"
        : null,
  );
  const [mode, setMode] = useState(accountMode(state));
  const [failed, setFailed] = useState(state === "page-failed");
  const [refused, setRefused] = useState(state === "edit-refused");
  const [changed, setChanged] = useState(state === "edit-changed");
  const [shortcuts, setShortcuts] = useState(true);
  const [knowledgeDecisions, setKnowledgeDecisions] = useState<
    Record<string, KnowledgeDecisions>
  >({});
  const [setupDismissed, setSetupDismissed] = useState(false);
  const [widgetDismissed, setWidgetDismissed] = useState(false);
  const [retried, setRetried] = useState<readonly WidgetKind[]>([]);
  const [href, setHref] = useState(() => routePath("home"));
  const key = `home-story:${state}`;
  const [decisions, setDecisions] = useState(() =>
    linked ? emptyDecisions : storedDecisions(key),
  );

  useEffect(() => {
    if (linked) return;
    keepDecisions(key, decisions);
    const pending = Object.entries(decisions.held).sort(
      ([, a], [, b]) => a.until - b.until,
    )[0];
    if (!pending) return;
    const [id, held] = pending;
    const timer = window.setTimeout(
      () => {
        setDecisions((previous) => {
          if (previous.held[id] !== held) return previous;
          return {
            ...previous,
            held: without(previous.held, id),
            resolved: [...previous.resolved, id],
            receipt:
              state === "answered-first"
                ? "Already answered by Priya in chat at 10:24 AM"
                : `${world.me.name} answered · ${held.label} · on the web · ${new Intl.DateTimeFormat("en-US", { hour: "numeric", minute: "2-digit" }).format(held.until)}`,
          };
        });
      },
      Math.max(0, held.until - Date.now()),
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [key, decisions, state, linked]);

  function navigate(address: string) {
    if (linked) {
      linked.onNavigate(address);
      return;
    }
    const target = sampleNavigationAddress(webBase, address, routeScope);
    if (!target || !isSampleDestination(target.id)) return;
    if (target.id === "home") setMode("ready");
    setHref(target.href);
  }

  function navigatePublished(address: string) {
    const target = sampleRouteAddress(webBase, address, routeScope);
    if (target) navigate(target.href);
  }

  function answer(
    request: Request,
    label: string,
    hold: boolean,
    optionId?: string,
  ) {
    setDecisions((previous) => {
      if (previous.resolved.includes(request.id) || previous.held[request.id])
        return previous;
      return hold
        ? {
            ...previous,
            held: {
              ...previous.held,
              [request.id]: {
                label,
                until:
                  Date.now() + (state === "answered-first" ? 1600 : 10_000),
                optionId,
              },
            },
          }
        : {
            ...previous,
            resolved: [...previous.resolved, request.id],
            receipt: `${world.me.name} answered · ${label} · on the web`,
          };
    });
  }

  function review(
    request: Request,
    verb: string,
    label: string,
    details?: DecisionDetails,
  ) {
    setDecisions((previous) => ({
      ...previous,
      resolved: [...previous.resolved, request.id],
      receipt: [
        `${verb} ${label}`,
        details?.version ? `version ${String(details.version)}` : undefined,
        taskVerdictReason(details),
      ]
        .filter(Boolean)
        .join(" · "),
      result:
        request.id === "R-35"
          ? verb === "Accepted"
            ? "accepted"
            : verb === "Declined"
              ? "declined"
              : "returned"
          : previous.result,
    }));
  }

  const current = data.requests.filter(
    ({ id }) => !decisions.resolved.includes(id),
  );
  const frame = {
    ...sharedFrame,
    counts: sampleCounts(
      current.length,
      data.spaces.map((space) => ({
        ...space,
        waiting: current.filter(({ target }) => target.spaceId === space.id)
          .length,
      })),
    ),
    spaces: data.spaces.map((space) => ({
      ...space,
      changed: data.changes.some((change) => change.space === space.id),
      waiting: current.filter((request) => request.target.spaceId === space.id)
        .length,
    })),
    namespace: personalStates.includes(state)
      ? {
          id: personalSpaceNamespace.id,
          name: world.me.name,
          initial: world.me.initial,
          href: routePath("namespace", { namespace: world.me.personal }),
        }
      : sharedFrame.namespace,
    viewer: data.viewer
      ? {
          name: "Dana Brooks",
          initial: "D",
          email: "dana@rowanfield.example",
        }
      : sharedFrame.viewer,
    singleKeyShortcuts: shortcuts,
    onSingleKeyShortcutsChange: setShortcuts,
    onNavigate: navigate,
    onSignOut: () => {
      navigate(routePath("sign_in"));
    },
    scrollPhoneWorkspace: true,
    spaceId: undefined,
    section: undefined,
    ...linked?.frame,
  };

  // The shell's links name the namespace, and the story has one.
  const shown = href.replace(/\?namespace=[^&#]*$/u, "");
  const me = useSampleMe(frame, {
    routed: Boolean(linked),
    rawFrame: !linked,
    origin: { phone },
    appearanceActive: shown === routePath("home"),
  });
  if (me.page) return me.page;
  if (shown === routePath("inbox")) {
    const reader = frame.viewer.name;
    const canDecide = (request: Request) =>
      !data.viewer &&
      !decisions.held[request.id] &&
      (request.assignedTo ?? world.me.name) === reader;

    return (
      <div className={css.destination}>
        <SpaceStorySession.Provider value={me.session}>
          <InboxStory
            state="default"

            phone={phone}
            linkedFrame={{ ...me.frame, signedIn: me.signedIn }}
            linkedQueue={{
              requests: current,
              canDecide,
              assignments: Object.fromEntries(
                current.map((request) => [
                  request.id,
                  { canAcknowledge: canDecide(request) },
                ]),
              ),
              chatHint: (request) =>
                canDecide(request)
                  ? sampleRequestChatHint({
                      request,
                      recipientId: request.assignedToId ?? "elena",
                      readerId: me.signedIn?.access.id ?? "elena",
                      askerId: request.askerId,
                      connections: sampleRequestConnections(
                        request.target.spaceId,
                      ),
                    })
                  : undefined,
              singleKeyShortcuts: shortcuts,
              onSingleKeyShortcutsChange: setShortcuts,
              outcomes: Object.fromEntries(
                Object.entries(decisions.held).map(
                  ([id, pick]) =>
                    [id, { verb: "Answered", answer: pick.label }] as const,
                ),
              ),
              heldPicks: decisions.held,
              onDecision: (subject, binding, label, details) => {
                const request = current.find(
                  (entry) => entry.id === subject.id,
                );
                const verb = request && decisionVerb(request, subject, binding);
                if (!request || !verb || !canDecide(request)) return;
                if (verb === "Answered")
                  answer(
                    request,
                    label,
                    !!details?.pickedOptionId,
                    details?.pickedOptionId,
                  );
                else review(request, verb, label, details);
                return { outcome: { verb, answer: label } };
              },
              onUndo: ({ id, namespaceId }) => {
                if (namespaceId !== world.org.slug) return;
                setDecisions((prior) => ({
                  ...prior,
                  held: without(prior.held, id),
                }));
              },
            }}
          />
        </SpaceStorySession.Provider>
        {
          <Button
            className={css.back}
            size="sm"
            variant="secondary"
            onClick={() => {
              navigate(routePath("home"));
            }}
          >
            Back to Home
          </Button>
        }
      </div>
    );
  }
  if (
    shown !== routePath("home") &&
    matchRoute(new URL(href, "https://lorebay.example.com").pathname)
  )
    return (
      <SpaceStoryDestination
        href={href}
        phone={phone}
        session={me.session}
        restrictedTo={me.frame.restrictedTo}
        released={me.frame.released}
        signedIn={me.signedIn}
        navigate={navigate}
        onBack={() => {
          navigate(routePath("home"));
        }}
      />
    );

  const widgetStates = Object.fromEntries(
    attentionStates
      .filter((item) => item.state === state && !retried.includes(item.kind))
      .map(({ kind, availability }) => [kind, availability]),
  );
  const focusedReview =
    state === "request-review" || state === "knowledge-review"
      ? current.find(
          ({ id }) => id === (state === "request-review" ? "R-35" : "R-34"),
        )
      : undefined;
  const focusedQuestion =
    state === "agent-answer"
      ? larkQuestion
      : state === "answer-receipts"
        ? requests[0]
        : undefined;
  const addressedHref = focusedQuestion?.target.href;
  const reviewTrail =
    focusedQuestion && addressedHref && state === "answer-receipts" ? (
      <ol className={css.trail}>
        <li>
          <strong>Answered</strong>
          <span>
            {world.me.name} · Use the Rule as written · on the web · 10:24 AM
          </span>
        </li>
        <li>
          <strong>Picked up</strong>
          <span>{focusedQuestion.asker} · 10:25 AM</span>
        </li>
        <li>
          <Link
            href={addressedHref}
            onClick={(event) => {
              event.preventDefault();
              navigate(addressedHref);
            }}
          >
            Addressed <Icon icon={ChevronRight} />
          </Link>
          <span>{focusedQuestion.asker} · 10:29 AM</span>
        </li>
      </ol>
    ) : undefined;
  const owner = world.people.find(({ id }) => id === "jordan");
  const rowanfieldHome =
    !linked ||
    linked.frame.namespace.href ===
      routePath("namespace", { namespace: world.org.slug });
  const mountedFrame = mountedStoryFrame(
    withStorySearch(
      { ...me.frame, onNavigate: me.navigatePackage },
      me.openRecord,
    ),
    webBase,
  );
  const page = me.linksToMe(
    <HomePageView
      webBase={webBase}
      spaceWidgets={linked?.spaceWidgets}
      navigation={sampleNavigation(
        me.frame,
        mountedFrame.onNavigate,
        linked ? linked.writable : !data.viewer,
      )}
      namespaceId={me.frame.namespace.id}
      frame={mountedFrame}
      phone={phone}
      mode={mode}
      state={failed ? "failed" : "ready"}
      canAnswer={linked ? linked.writable : !data.viewer}
      canEdit={linked ? linked.writable : true}
      canStart={linked ? linked.writable : !data.viewer}
      canSeeStorage={state === "lead"}
      canBrowseSpaces={state === "no-space"}
      spaceOwner={
        owner && {
          name:
            state === "ask-long-name"
              ? "Aleksandra Wiśniewska-Kowalczyk de la Fuente"
              : owner.name,
          href: routePath("member", {
            namespace: world.org.slug,
            username: "jordan",
          }),
        }
      }
      inboxBanner={
        state.startsWith("invited") && (
          <SlotPlaceholder name="inboxBanner" layout="block" />
        )
      }
      homeEmpty={
        state === "personal-empty" && (
          <SlotPlaceholder name="homeEmpty" layout="block" />
        )
      }
      emptyCard={
        state === "invited-connected" ? (
          <ConnectedNextCard
            tool="codex"
            label="Codex"
            message={firstSpace.message("Codex")}
            phone={phone}
            tools={joinTools(agentServer)}
            onChoose={() => undefined}
            secondary
          />
        ) : [
            "connect-ai",
            "connect-ai-org",
            "connect-ai-space",
            "invited-personal",
          ].includes(state) ? (
          <ConnectAiCard
            organization={
              ["connect-ai-org", "connect-ai-space"].includes(state)
                ? world.org.name
                : undefined
            }
            tools={joinTools(agentServer)}
            phone={phone}
            address={
              ["connect-ai-org", "connect-ai-space"].includes(state)
                ? `${agentServer}${routePath("home")}?namespace=${world.org.slug}`
                : agentServer
            }
            onChoose={() => undefined}
            line={<SlotPlaceholder name="inboxEmpty" layout="block" />}
          />
        ) : undefined
      }
      personal={{
        state: "ready",
        onCreateSpace: () => {
          navigate(routePath("namespace", { namespace: world.me.personal }));
        },
      }}
      firstName={frame.viewer.name.split(" ")[0] ?? frame.viewer.name}
      firstVisit={data.firstVisit}
      attention={(linked ? linked.viewer : data.viewer) ? "changes" : "waiting"}
      layout={layout}
      onLayoutChange={setLayout}
      edit={
        editing
          ? {
              layout: draft,
              panel,
              onPanelChange: setPanel,
              onItemsChange: (items) => {
                setDraft((old) => ({ ...old, items }));
              },
              onPinOrderChange: phone
                ? (pinIds) => {
                    setDraft((old) => ({ ...old, pinIds }));
                    return true;
                  }
                : undefined,
              onCancel: () => {
                setChanged(false);
                setEditing(false);
                setPanel(null);
              },
              layoutChanged: changed,
              onSave: () => {
                if (refused) {
                  setRefused(false);
                  throw new Error("The save failed");
                }
                setChanged(false);
                setLayout(draft);
                setEditing(false);
                setPanel(null);
              },
              onReset: () => {
                setDraft(startLayout(draft.id));
              },
              onAdd: (kind) => {
                if (draft.items.length >= homeWidgetLimit || !widgetKind(kind))
                  return false;
                const storageSpace =
                  kind === "storage"
                    ? data.spaces.find(({ id, lead }) => lead && id === "crew")
                    : undefined;
                if (kind === "storage" && !storageSpace) return false;
                const next = widget(kind, "S", `added-${crypto.randomUUID()}`);
                const added = storageSpace
                  ? {
                      ...next,
                      space: storageSpace.id,
                      scope: [storageSpace.id],
                      subjectSpaceId: storageSpace.id,
                    }
                  : next;
                setDraft((old) =>
                  old.items.length >= homeWidgetLimit
                    ? old
                    : { ...old, items: [...old.items, added] },
                );
                return true;
              },
            }
          : undefined
      }
      onStartEdit={(next) => {
        setDraft(layout);
        setEditing(true);
        setPanel(next);
      }}
      onTemplateChange={(id) => {
        if (editing) setDraft(startLayout(id));
        else {
          setLayout(startLayout(id));
          setSetupDismissed(true);
        }
        setPanel(null);
      }}
      onOpenAddress={mountedFrame.onNavigate}
      onRefresh={() => {
        setFailed(false);
        setMode("ready");
      }}
      onRetryWidget={(kind) => {
        setRetried((prior) => [...prior, kind]);
      }}
      widgetStates={widgetStates}
      leftSpace={
        state === "left-space" ? { itemId: "results", name: "Ops" } : undefined
      }
      notices={{
        setup: !setupDismissed && data.firstVisit,
        template:
          !setupDismissed && state === "suggested" ? "decide" : undefined,
        widget:
          !widgetDismissed && state === "suggested-widget"
            ? "knowledge"
            : undefined,
      }}
      onDismissNotice={(notice) => {
        if (notice === "setup") setSetupDismissed(true);
        else setWidgetDismissed(true);
      }}
      spaces={linked ? linked.frame.spaces : data.spaces}
      queue={
        linked
          ? linked.queue
          : {
              requests: current,
              receipts: Object.fromEntries(
                Object.entries(decisions.held).map(([id, held]) => [
                  id,
                  {
                    id: `${id}:${String(held.until)}`,
                    text: `Answered ${held.label}`,
                    onUndo: ({ namespaceId }) => {
                      if (namespaceId !== me.frame.namespace.id) return false;
                      setDecisions((prior) => ({
                        ...prior,
                        held: without(prior.held, id),
                      }));
                      return true;
                    },
                  },
                ]),
              ),
              latestReceipt: decisions.receipt
                ? { text: decisions.receipt }
                : undefined,
              onAnswer: answer,
            }
      }
      focused={
        focusedQuestion
          ? { request: focusedQuestion, trail: reviewTrail }
          : state === "goal-prompt"
            ? { kind: "goals" }
            : undefined
      }
      focusedReview={focusedReview}
      knowledgeReviews={
        linked || data.knowledgeBatches
          ? undefined
          : Object.fromEntries(
              Object.entries(homeKnowledgeReviews).map(([id, review]) => [
                id,
                {
                  ...review,
                  decisions: knowledgeDecisions[id],
                  onDecisions: (next: KnowledgeDecisions) => {
                    setKnowledgeDecisions((prior) => ({
                      ...prior,
                      [id]: next,
                    }));
                  },
                },
              ]),
            )
      }
      ResultReview={
        linked
          ? undefined
          : ({ request, onClose }) => (
              <HomeTaskReview
                key={request.id}
                request={request}
                session={me.session}
                phone={phone}
                onNavigate={navigatePublished}
                onClose={onClose}
                onVerdict={(verdict, version, reason, details) => {
                  review(
                    request,
                    verdict === "accepted"
                      ? "Accepted"
                      : verdict === "declined"
                        ? "Declined"
                        : "Changes requested",
                    request.target.title,
                    { ...details, version, reason: reason ?? details?.reason },
                  );
                }}
              />
            )
      }
      resultReview={linked ? undefined : decisions.result}
      onReview={linked ? undefined : review}
      goals={rowanfieldHome ? data.goals : []}
      currentGoals={rowanfieldHome ? data.currentGoals : []}
      newestSpaceId="crew"
      agents={rowanfieldHome ? data.agents : []}
      contributors={contributors}
      changes={linked ? linked.changes : data.changes}
      changesByGoal={linked ? undefined : data.changesByGoal}
      widgets={linked ? linked.widgets : data.widgets}
      homeUpkeep={homeUpkeep}
      hostWidget={hostWidget}
    />,
  );
  return (
    <SpaceStoryLinks navigate={me.navigatePackage}>{page}</SpaceStoryLinks>
  );
}
