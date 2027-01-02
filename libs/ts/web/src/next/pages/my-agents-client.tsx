"use client";

import { useLocale, useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { useRouter, useSearchParams } from "next/navigation";
import {
  startTransition,
  useCallback,
  useContext,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import type { Translate } from "@lorebay/ui/messages";

import type { ReturnedAndFailedAgentRecord } from "@lorebay/ui/returned-and-failed";
import { agentPromptResponse, type AgentListPage } from "../../api/agents";
import { joinPromptTool, type JoinPromptTool } from "../../api/space-settings";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import {
  basedRouteHref,
  followRouteLink,
  relayedDecisionsHref,
  routeIsVisible,
} from "../../shell/route-navigation";
import { FrameContext } from "../../shell/frame-context";
import { FrameOfflineRetry } from "../../shell/offline-retry";
import { waitForTaskOpenings } from "../../shell/opening";
import { useWebSettings } from "../../shell/web-settings";
import {
  MyAgentsView,
  type MyAgentsViewProps,
} from "../../views/agents/my-agents/my-agents-view";
import type {
  AgentDecision,
  AgentOrder,
  AgentRecord,
} from "../../views/agents/my-agents/model";
import {
  agentFilters,
  agentRow,
  agentsQuery,
  queryFromUiFilters,
  toSearch,
  uiFilters,
  type AgentMemberSpace,
  type AgentPageFacts,
  type AgentsQuery,
} from "./agents-data";
import { fetchAgentPrompt } from "./agent-prompt-read";
import { ConnectAi } from "./connect-ai-client";
import type { Connect } from "./connect-ai-data";
import { joinToolCatalog, joinToolLabel } from "./join-tools";
import { useDecisionOutcomes } from "./request-held";
import {
  clientHold,
  decisionIntent,
  holdDelay,
  holdFromResult,
  holdOutcome,
  pickHoldState,
  refreshErrorCodes,
  requestUnavailable,
  sendDecision,
  undoIntent,
  type ClientHold,
} from "./request-decision";
import {
  projectFocusedRequest,
  type FocusedRequestModel,
} from "./request-projection";
import { useAgentDisconnect } from "./use-agent-disconnect";
import { useAgentRoster } from "./use-agent-roster";
import {
  useJoinControl,
  type ConnectCheck,
  type InitialJoin,
} from "./use-join-control";
import { usePhone } from "./use-phone";
import { watchReadReturn } from "./use-fresh-read";

function LiveToastMessage({ render }: { render: (t: Translate) => ReactNode }) {
  return render(useTranslations());
}

export type MyAgentsClientProps = {
  namespace: {
    id: string;
    slug: string;
    name: string;
    kind: "personal" | "org";
  };
  viewerId: string;
  unjoinedTools?: MyAgentsViewProps["unjoinedTools"];
  username?: string;
  timeZone: string;
  webBase: string;
  connectCheck: ConnectCheck;
  source: string;
  initialPage: AgentListPage;
  initialFacts?: AgentPageFacts;
  initialNowMs: number;
  initialQuery: AgentsQuery;
  preservedNamespace?: string;
  memberSpaces: readonly AgentMemberSpace[];
  initialJoin?: InitialJoin;
  initialTool?: JoinPromptTool;
  connect?: Connect;
  /** Opens the connect steps on arrival, for the space `initialJoin` holds. */
  openConnect?: boolean;
  /** The org has a space the person, in none, may join. */
  openSpaces?: boolean;
  returnedAndFailed?:
    | { kind: "ready"; records: readonly ReturnedAndFailedAgentRecord[] }
    | { kind: "failed" };
  otherNamespaces: readonly { slug: string; name: string; count: number }[];
  permissions: readonly string[];
  myAgentsBand?: ReactNode;
  myAgentsSetupLine?: ReactNode;
  setupCardLine?: ReactNode;
  agentRefusalEnd?: Readonly<Record<string, ReactNode>>;
};

function searchKey(query: AgentsQuery, preservedNamespace?: string) {
  return toSearch(query, preservedNamespace).toString();
}

type QueryEntry = {
  seq: number;
  key: string;
  dispatched: boolean;
};

function lastDispatchedKey(local: readonly QueryEntry[]): string | undefined {
  for (let index = local.length - 1; index >= 0; index -= 1) {
    const entry = local[index];
    if (entry?.dispatched) return entry.key;
  }
  return undefined;
}

function MyAgentsClientInNamespace({
  namespace,
  viewerId,
  unjoinedTools,
  username,
  timeZone,
  webBase,
  connectCheck,
  source,
  initialPage,
  initialFacts,
  initialNowMs,
  initialQuery,
  preservedNamespace,
  memberSpaces,
  initialJoin,
  initialTool,
  connect,
  openConnect = false,
  openSpaces = false,
  returnedAndFailed,
  otherNamespaces,
  permissions,
  myAgentsBand,
  myAgentsSetupLine,
  setupCardLine,
  agentRefusalEnd,
}: MyAgentsClientProps) {
  const t = useTranslations();
  const locale = useLocale();
  const format = useFormats();
  const searchDelayMs = useWebSettings().forms.searchDelayMs;
  const frameContext = useContext(FrameContext);
  const frameOffline = useContext(FrameOfflineRetry) !== null;
  if (!frameContext) {
    throw new Error("MyAgentsClient requires FrameContext from FrameRoute.");
  }
  const phone = usePhone();
  const router = useRouter();
  const searchParams = useSearchParams();
  const connectParam = searchParams.get("connect") ?? "";
  const toolParam = searchParams.get("tool") ?? "";
  const addressKey = `${connectParam}\0${toolParam}`;

  const [queryState, setQueryState] = useState<{
    shown: AgentsQuery;
    synced: AgentsQuery;
    syncedNamespace: string;
    local: readonly QueryEntry[];
  }>(() => ({
    shown: initialQuery,
    synced: initialQuery,
    syncedNamespace: namespace.id,
    local: [],
  }));
  if (
    queryState.synced !== initialQuery ||
    queryState.syncedNamespace !== namespace.id
  ) {
    const sameNamespace = queryState.syncedNamespace === namespace.id;
    const arrivedKey = searchKey(initialQuery, preservedNamespace);
    const ackIndex = sameNamespace
      ? queryState.local.findIndex(
          (entry) => entry.dispatched && entry.key === arrivedKey,
        )
      : -1;
    if (ackIndex >= 0) {
      const remaining = queryState.local.slice(ackIndex + 1);
      const keepShown =
        remaining.length > 0 ||
        (queryState.shown.q.trim() === initialQuery.q &&
          searchKey(queryState.shown, preservedNamespace) === arrivedKey);
      setQueryState({
        shown: keepShown ? queryState.shown : initialQuery,
        synced: initialQuery,
        syncedNamespace: namespace.id,
        local: remaining,
      });
    } else if (
      sameNamespace &&
      queryState.local.length > 0 &&
      arrivedKey === searchKey(queryState.synced, preservedNamespace)
    ) {
      setQueryState({
        ...queryState,
        synced: initialQuery,
      });
    } else {
      setQueryState({
        shown: initialQuery,
        synced: initialQuery,
        syncedNamespace: namespace.id,
        local: [],
      });
    }
  }
  const shownQuery = queryState.shown;
  const [receipt, setReceipt] = useState<ReactNode>();
  const showLiveReceipt = useCallback(
    (render: (translate: Translate) => string) => {
      setReceipt(<LiveToastMessage render={render} />);
    },
    [],
  );
  const [selection, setSelection] = useState<MyAgentsViewProps["selection"]>(
    openConnect ? { kind: "join" } : null,
  );
  const [decisions, setDecisions] = useState<Record<string, AgentDecision>>({});
  const holdTimers = useRef(new Map<string, number>());
  const seededDecisions = useRef(new Set<string>());
  const heldDecisions = useRef(new Map<string, string>());
  const outcomes = useDecisionOutcomes(namespace.id);
  const scheduledHolds = useRef(new Map<string, string>());
  useEffect(
    () => () => {
      for (const timer of holdTimers.current.values()) {
        window.clearTimeout(timer);
      }
      holdTimers.current.clear();
    },
    [],
  );
  const pendingQuery = useRef(shownQuery);
  const lastNavKey = useRef(searchKey(initialQuery, preservedNamespace));
  const nextSeq = useRef(0);
  const searchTimer = useRef<number | undefined>(undefined);
  useLayoutEffect(() => {
    pendingQuery.current = queryState.shown;
    lastNavKey.current =
      lastDispatchedKey(queryState.local) ??
      searchKey(queryState.synced, preservedNamespace);
    if (queryState.local.length === 0 && searchTimer.current !== undefined) {
      window.clearTimeout(searchTimer.current);
      searchTimer.current = undefined;
    }
  }, [queryState, preservedNamespace]);
  useEffect(
    () => () => {
      if (searchTimer.current !== undefined) {
        window.clearTimeout(searchTimer.current);
      }
    },
    [],
  );

  const navigateQuery = (next: AgentsQuery, immediate = true) => {
    const seq = ++nextSeq.current;
    const nextKey = searchKey(next, preservedNamespace);
    pendingQuery.current = next;
    if (searchTimer.current !== undefined) {
      window.clearTimeout(searchTimer.current);
      searchTimer.current = undefined;
    }

    const replaceUrl = () => {
      const search = toSearch(next, preservedNamespace).toString();
      const baseHref =
        basedRouteHref(webBase, "my_agents") ?? routePath("my_agents");
      const url = new URL(baseHref, window.location.origin);
      url.search = search;
      startTransition(() => {
        router.replace(url.href, { scroll: false });
      });
    };

    const commit = () => {
      searchTimer.current = undefined;
      if (lastNavKey.current === nextKey) {
        setQueryState((prev) => ({
          ...prev,
          local: prev.local.filter((entry) => entry.seq !== seq),
        }));
        return;
      }
      lastNavKey.current = nextKey;
      setQueryState((prev) => ({
        ...prev,
        local: prev.local.map((entry) =>
          entry.seq === seq ? { ...entry, dispatched: true } : entry,
        ),
      }));
      replaceUrl();
    };

    const willDispatchImmediately = immediate && lastNavKey.current !== nextKey;
    if (willDispatchImmediately) {
      lastNavKey.current = nextKey;
    }
    setQueryState((prev) => ({
      ...prev,
      shown: next,
      local: [
        ...prev.local.filter((entry) => entry.dispatched),
        ...(immediate && !willDispatchImmediately
          ? []
          : [{ seq, key: nextKey, dispatched: willDispatchImmediately }]),
      ],
    }));
    if (willDispatchImmediately) {
      replaceUrl();
    } else if (!immediate) {
      searchTimer.current = window.setTimeout(commit, searchDelayMs);
    }
  };

  const roster = useAgentRoster({
    source,
    initialPage,
    initialFacts,
    initialNowMs,
    namespace: namespace.id,
    query: initialQuery,
    webBase,
  });

  const reloadAll = async () => {
    try {
      await roster.reloadFirstPage();
      startTransition(() => {
        router.refresh();
      });
    } catch {
      // Keep any offline or failure notice intact if retry fails.
    }
  };

  const rereadFailedAgents = useEffectEvent(() => {
    if (
      document.visibilityState === "hidden" ||
      !roster.liveItems.some(({ status }) => status === "failed")
    )
      return;
    // Back can restore this roster before the task's keepalive opening completes.
    void roster
      .reloadFirstPage(waitForTaskOpenings(namespace.id))
      .catch(() => undefined);
  });
  useLayoutEffect(() => {
    rereadFailedAgents();
    return watchReadReturn(
      () => undefined,
      () => {
        rereadFailedAgents();
      },
    );
  }, []);

  const disconnect = useAgentDisconnect({
    namespaceId: namespace.id,
    namespaceSlug: namespace.slug,
    namespaceName: namespace.name,
    permissions,
    viewerId,
    readUnfilteredAll: roster.readUnfilteredAll,
    reloadRoster: reloadAll,
    onReceipt: setReceipt,
  });

  const {
    activeToolCode,
    activeSpaceId,
    join: joinControl,
    joinFlow,
    open: openJoin,
  } = useJoinControl({
    namespace: { id: namespace.id, slug: namespace.slug, name: namespace.name },
    memberSpaces,
    initialJoin,
    initialTool,
    initialView:
      openConnect && initialJoin?.connectedTool === null ? "connect" : "prompt",
    webBase,
    flowOpen: selection?.kind === "join",
    check: connectCheck,
    onReceipt: showLiveReceipt,
  });
  const [connectAddress, setConnectAddress] = useState<{
    seen: string;
    local: string | null;
    pushed: boolean;
  }>({ seen: addressKey, local: null, pushed: false });
  const updateConnectUrl = useCallback(
    (
      open: boolean,
      spaceId?: string,
      tool?: JoinPromptTool,
      mode: "replace" | "push" = "replace",
    ) => {
      const baseHref =
        basedRouteHref(webBase, "my_agents") ?? routePath("my_agents");
      const url = new URL(baseHref, window.location.origin);
      if (preservedNamespace)
        url.searchParams.set("namespace", preservedNamespace);
      let nextConnect = "";
      let nextTool = "";
      if (open) {
        const useAccount = joinFlow
          ? !joinFlow.inSpace
          : Boolean(initialJoin?.account);
        nextConnect = !useAccount && spaceId ? spaceId : "1";
        url.searchParams.set("connect", nextConnect);
        if (tool) {
          nextTool = tool;
          url.searchParams.set("tool", tool);
        }
      }
      if (mode === "push") {
        window.history.pushState(null, "", url.href);
      } else {
        window.history.replaceState(null, "", url.href);
      }
      const nextKey = `${nextConnect}\0${nextTool}`;
      setConnectAddress((current) => ({
        seen: current.seen,
        local: nextKey === current.seen ? null : nextKey,
        pushed: mode === "push" ? true : open ? current.pushed : false,
      }));
    },
    [initialJoin?.account, joinFlow, preservedNamespace, webBase],
  );
  const join = joinControl && {
    ...joinControl,
    onConnect: () => {
      openJoin("connect", joinControl.target.id);
      updateConnectUrl(true, joinControl.target.id, undefined, "push");
      setSelection({ kind: "join" });
    },
  };
  const connectTools = joinToolCatalog.map(({ code }) => ({
    id: code,
    label: joinToolLabel(code, t),
  }));
  const showToolGrid =
    Boolean(join || (initialJoin?.account && frameOffline)) &&
    (!connect || connect.state.kind === "card");

  if (addressKey !== connectAddress.seen) {
    if (connectAddress.local === addressKey) {
      setConnectAddress({
        seen: addressKey,
        local: null,
        pushed: connectAddress.pushed,
      });
    } else {
      setConnectAddress({ seen: addressKey, local: null, pushed: false });
      if (!connectParam) {
        setSelection((current) => (current?.kind === "join" ? null : current));
      } else {
        const targetSpaceId =
          connectParam === "1"
            ? (initialJoin?.spaceId ?? joinControl?.target.id)
            : memberSpaces.find(({ id }) => id === connectParam)?.id;
        if (targetSpaceId) {
          const parsedTool = joinPromptTool.safeParse(toolParam);
          const nextTool = parsedTool.success ? parsedTool.data : undefined;
          const nextView =
            initialJoin?.connectedTool === null ? "connect" : "prompt";
          openJoin(nextView, targetSpaceId, nextTool);
          setSelection({ kind: "join" });
        }
      }
    }
  }

  const syncedJoinFlow = joinFlow && {
    ...joinFlow,
    onToolChange: (id?: string) => {
      joinFlow.onToolChange(id);
      const parsed = id ? joinPromptTool.safeParse(id) : undefined;
      updateConnectUrl(
        true,
        activeSpaceId ?? joinControl?.target.id,
        parsed?.success ? parsed.data : undefined,
      );
    },
    onTargetChange: (id: string) => {
      joinFlow.onTargetChange(id);
      updateConnectUrl(true, id, activeToolCode);
    },
  };

  const openAgentPage = (id: string) => {
    const href = basedRouteHref(webBase, "agent", { name: id });
    if (!href) return;
    const url = new URL(href, window.location.origin);
    if (preservedNamespace) {
      url.searchParams.set("namespace", namespace.slug);
    }
    frameContext.frame.onNavigate(url.href);
  };

  const viewerOnly =
    memberSpaces.length > 0 &&
    memberSpaces.every(({ role }) => role === "viewer");

  const formatOptions = {
    nowMs: roster.nowMs,
    viewerId,
    namespaceSlug: namespace.slug,
    webBase,
    facts: roster.facts,
    t,
    format,
  };
  const modelsByAgent = new Map<string, FocusedRequestModel>();
  const modelsById = new Map<string, FocusedRequestModel>();
  for (const [agentId, detail] of Object.entries(
    roster.facts.waitingRequests,
  )) {
    const model = projectFocusedRequest(t, detail, {
      webBase,
      locale,
      now: roster.nowMs,
      timeZone,
      namespace: namespace.slug,
      namespaceId: namespace.id,
      reader: viewerId,
    });
    modelsByAgent.set(agentId, model);
    modelsById.set(model.id, model);
  }
  const liveRecords = roster.liveItems.map((item) => {
    const record = agentRow(item, formatOptions).record;
    if (item.status !== "waiting_on_you") return record;
    const model = modelsByAgent.get(item.id);
    return model
      ? { ...record, request: { ...model.request, id: model.id } }
      : record;
  });
  const effectiveSelection =
    selection?.kind === "request" && !modelsById.has(selection.id)
      ? null
      : selection;
  const historyRecords = roster.historyItems.flatMap((item) => {
    const mapped = agentRow(item, formatOptions);
    if (!mapped.historyLine) return [];
    return [
      {
        ...mapped.record,
        historyLine: mapped.historyLine,
        // The join prompt, with the connect step while no tool is live, brings it back.
        ...(!viewerOnly && join
          ? {
              bringBack: () => {
                openJoin(join.connected ? "prompt" : "connect");
                updateConnectUrl(true, join.target.id, undefined, "push");
                setSelection({ kind: "join" });
              },
            }
          : {}),
      },
    ];
  });

  const spaces = memberSpaces.map(({ id, slug, name, role }) => ({
    id,
    name,
    href: basedRouteHref(webBase, "space", {
      namespace: namespace.slug,
      space: slug,
    }),
    role: t("web.agents.myAgents.role", { role }),
    roleCode: role,
  }));

  const canCreateSpace =
    permissions.includes("write_content") &&
    (namespace.kind !== "personal" ||
      isReleased("personal_spaces", frameContext.frame.released));

  const personalAgents =
    otherNamespaces.find(({ slug }) => slug === username)?.count ?? 0;

  const viewState: MyAgentsViewProps["state"] =
    roster.offline || frameOffline ? "offline-cached" : "ready";

  const onSelection: MyAgentsViewProps["onSelection"] = (next) => {
    if (next?.kind === "agent") {
      const found =
        liveRecords.find(({ id }) => id === next.id) ??
        historyRecords.find(({ id }) => id === next.id);
      if (found) openAgentPage(found.id);
      return;
    }
    if (next?.kind === "join") {
      openJoin("connect");
      updateConnectUrl(true, joinControl?.target.id, undefined, "push");
      setSelection({ kind: "join" });
      return;
    }
    if (next === null && selection?.kind === "join") {
      if (connectAddress.pushed) {
        setConnectAddress((current) => ({ ...current, pushed: false }));
        window.history.back();
      } else {
        updateConnectUrl(false);
      }
    }
    setSelection(next);
  };

  const canAnswer = (id: string) => {
    const model = modelsById.get(id);
    return Boolean(
      model &&
      model.status === "pending" &&
      model.allowedVerbs.length > 0 &&
      !roster.offline,
    );
  };

  const clearDecision = (id: string) => {
    heldDecisions.current.delete(id);
    setDecisions((current) => {
      if (!current[id]) return current;
      return Object.fromEntries(
        Object.entries(current).filter(([key]) => key !== id),
      );
    });
  };

  const clearHoldTimer = (id: string) => {
    const previous = holdTimers.current.get(id);
    if (previous !== undefined) {
      window.clearTimeout(previous);
      holdTimers.current.delete(id);
    }
  };

  const scheduleReload = (id: string, until: number) => {
    clearHoldTimer(id);
    const timer = window.setTimeout(() => {
      holdTimers.current.delete(id);
      void reloadAll();
    }, holdDelay(until));
    holdTimers.current.set(id, timer);
  };

  const recordDecision = (
    id: string,
    decision: AgentDecision,
    holdId?: string,
  ) => {
    seededDecisions.current.delete(id);
    if (holdId !== undefined) heldDecisions.current.set(id, holdId);
    else heldDecisions.current.delete(id);
    setDecisions((current) => ({ ...current, [id]: decision }));
  };

  const undoHeldDecision = async (
    id: string,
    model: FocusedRequestModel,
    version: number,
    held?: string,
  ) => {
    const idempotencyKey = newIdempotencyKey();
    const undone = await outcomes.run(id, idempotencyKey, () =>
      sendDecision(
        model.writeTarget,
        { kind: "undo", version, held },
        idempotencyKey,
      ),
    );
    if (undone && undone !== "accepted" && !undone.ok) {
      setReceipt(refusalText(t, undone) ?? requestUnavailable(t));
      if (refreshErrorCodes.has(undone.code)) void reloadAll();
      return;
    }
    if (undone === "accepted" || undone?.ok) {
      clearHoldTimer(id);
      scheduledHolds.current.delete(id);
      clearDecision(id);
    }
    void reloadAll();
  };

  const syncFetchedDecisions = useEffectEvent(() => {
    const seeded = new Map<string, AgentDecision>();
    const seededIds = new Set<string>();
    const held = new Map<string, ClientHold>();
    const holdKeys = new Map<string, string>();
    for (const model of modelsById.values()) {
      const hold =
        model.status === "pending" ? clientHold(model.hold) : undefined;
      const outcome = holdOutcome(hold, model.outcome);
      if (!outcome) continue;
      seededIds.add(model.id);
      if (hold) {
        held.set(model.id, hold);
        holdKeys.set(
          model.id,
          `${hold.optionId}:${hold.optionLabel}:${String(model.hold?.remainingMs ?? 0)}`,
        );
      }
      const version = hold ? undoIntent(model)?.version : undefined;
      seeded.set(
        model.id,
        version !== undefined
          ? {
              outcome,
              undo: () => {
                void undoHeldDecision(model.id, model, version, hold?.id);
              },
            }
          : { outcome },
      );
    }
    const previousSeeded = seededDecisions.current;
    for (const id of [...heldDecisions.current.keys()]) {
      if (seeded.has(id) || previousSeeded.has(id) || !modelsById.has(id)) {
        heldDecisions.current.delete(id);
      }
    }
    for (const [id, hold] of held) {
      heldDecisions.current.set(id, hold.id);
    }
    setDecisions((current) => {
      let changed = false;
      const next: Record<string, AgentDecision> = {};
      for (const [id, decision] of Object.entries(current)) {
        if (seeded.has(id) || previousSeeded.has(id) || !modelsById.has(id)) {
          changed = true;
          continue;
        }
        next[id] = decision;
      }
      for (const [id, decision] of seeded) {
        next[id] = decision;
        changed = true;
      }
      return changed ? next : current;
    });
    seededDecisions.current = seededIds;
    for (const [id, key] of holdKeys) {
      if (scheduledHolds.current.get(id) === key) continue;
      const hold = held.get(id);
      if (!hold) continue;
      scheduleReload(id, hold.until);
      scheduledHolds.current.set(id, key);
    }
    for (const id of [...scheduledHolds.current.keys()]) {
      if (holdKeys.has(id)) continue;
      scheduledHolds.current.delete(id);
      clearHoldTimer(id);
    }
  });

  useEffect(() => {
    syncFetchedDecisions();
  }, [roster.facts.waitingRequests]);

  const onDecision: MyAgentsViewProps["onDecision"] = async (
    id,
    verb,
    answer,
    _pointer,
    details,
  ) => {
    const model = modelsById.get(id);
    if (!model || roster.offline) return;
    const intent = decisionIntent(
      model,
      verb,
      answer,
      details,
      model.status === "pending" ? heldDecisions.current.get(id) : undefined,
    );
    if (!intent) return;
    const idempotencyKey = newIdempotencyKey();
    const result = await outcomes.run(id, idempotencyKey, () =>
      sendDecision(model.writeTarget, intent, idempotencyKey),
    );
    if (!result || result === "accepted") {
      void reloadAll();
      return;
    }
    if (!result.ok) {
      setReceipt(refusalText(t, result) ?? requestUnavailable(t));
      if (refreshErrorCodes.has(result.code)) void reloadAll();
      return;
    }
    if (intent.kind === "option") {
      const state = pickHoldState(result.value);
      if (state === "beaten" || state === "taken_back") {
        setReceipt(requestUnavailable(t));
        void reloadAll();
        return;
      }
      const hold = holdFromResult(result.value);
      if (hold) {
        recordDecision(
          id,
          {
            outcome: { verb: "Answered", answer: hold.optionLabel },
            undo: () => {
              void undoHeldDecision(id, model, intent.version, hold.id);
            },
          },
          hold.id,
        );
        scheduleReload(id, hold.until);
        return;
      }
      recordDecision(id, {
        outcome: { verb: "Answered", answer: intent.label },
      });
      void reloadAll();
      return;
    }
    if (intent.kind === "text") {
      recordDecision(id, {
        outcome: { verb: "Answered", answer: intent.text },
      });
      void reloadAll();
      return;
    }
    if (intent.kind === "approve") {
      recordDecision(id, {
        outcome: { verb: "Approved", answer: model.request.question },
      });
      void reloadAll();
      return;
    }
    if (intent.kind !== "decline") return;
    recordDecision(id, {
      outcome: {
        verb: "Declined",
        answer: model.request.question,
        message: intent.reason
          ? t("web.agents.myAgents.outcomeDeclinedReason", {
              reason: intent.reason,
            })
          : undefined,
      },
    });
    void reloadAll();
  };

  const onOpenHistory = (record: AgentRecord) => {
    openAgentPage(record.id);
  };

  const liveById = new Set(liveRecords.map(({ id }) => id));

  const agentHref = (id: string) => {
    const href = basedRouteHref(webBase, "agent", { name: id });
    if (!href) return undefined;
    if (!preservedNamespace) return href;
    const url = new URL(href, webBase);
    url.searchParams.set("namespace", namespace.slug);
    return url.href;
  };
  const canOpenAgent = routeIsVisible(
    {
      released: frameContext.frame.released,
      restrictedTo: frameContext.frame.restrictedTo,
    },
    "agent",
  );
  const returnedWidget: MyAgentsViewProps["returnedAndFailed"] =
    returnedAndFailed?.kind === "failed"
      ? {
          subject: "agents",
          records: [],
          state: {
            kind: "failed",
            onRetry: () => {
              router.refresh();
            },
          },
        }
      : returnedAndFailed
        ? {
            subject: "agents",
            records: returnedAndFailed.records.map((record) => ({
              ...record,
              agentHref: canOpenAgent ? agentHref(record.id) : undefined,
            })),
            onNavigateAgent: canOpenAgent
              ? (href, event) => {
                  followRouteLink(event, href, frameContext.frame.onNavigate);
                }
              : undefined,
          }
        : undefined;

  return (
    <MyAgentsView
      frame={frameContext.frame}
      namespace={namespace.name}
      navigation={{
        namespace: namespace.slug,
        permissions: new Set(permissions),
        spaces: frameContext.frame.spaces,
      }}
      phone={phone}
      records={liveRecords}
      unjoinedTools={unjoinedTools}
      returnedAndFailed={returnedWidget}
      page={{
        total: roster.total,
        continuation: {
          kind: roster.continuationKind,
          onLoadMore: () => {
            void roster.loadMore();
          },
        },
        filters: agentFilters(roster.counts, memberSpaces, shownQuery, t),
      }}
      sponsoredCount={roster.total}
      personalAgents={personalAgents}
      namespaceKind={namespace.kind}
      username={username}
      otherNamespaces={otherNamespaces}
      spaces={spaces}
      state={viewState}
      selection={effectiveSelection}
      onSelection={onSelection}
      join={initialJoin?.account && frameOffline ? undefined : join}
      joinFlow={syncedJoinFlow}
      canAnswer={canAnswer}
      decisions={decisions}
      decisionNotes={outcomes.notes}
      decisionLocks={outcomes.lost}
      onDecision={onDecision}
      onOpenHistory={onOpenHistory}
      actionsFor={(id) => {
        const item =
          roster.liveItems.find((entry) => entry.id === id) ??
          roster.historyItems.find((entry) => entry.id === id);
        const isSponsor = item?.sponsor === viewerId;
        const relayedHref = isSponsor
          ? relayedDecisionsHref(
              webBase,
              {
                released: frameContext.frame.released,
                restrictedTo: frameContext.frame.restrictedTo,
                namespace: namespace.slug,
                permissions: new Set(permissions),
                spaces: frameContext.frame.spaces,
              },
              id,
            )
          : undefined;
        if (liveById.has(id)) {
          return {
            relayedHref,
            disconnect: () => {
              const target = liveRecords.find((entry) => entry.id === id);
              if (target)
                void disconnect.openOne({
                  id: target.id,
                  name: target.name,
                  isSponsor,
                });
            },
          };
        }
        return relayedHref ? { relayedHref } : undefined;
      }}
      empty={{
        createSpaceHref: openSpaces
          ? basedRouteHref(webBase, "namespace", {
              namespace: namespace.slug,
            })
          : undefined,
        onCreateSpace:
          !openSpaces && canCreateSpace
            ? frameContext.frame.onCreateSpace
            : undefined,
        accountJoin: initialJoin?.account,
        openSpaces: openSpaces ? namespace.name : undefined,
        connect: connect && (
          <ConnectAi
            data={connect}
            webBase={webBase}
            released={frameContext.frame.released}
            restrictedTo={frameContext.frame.restrictedTo}
            phone={phone}
            route="my_agents"
            solo={!frameContext.frame.counts.waiting && !unjoinedTools?.length}
          />
        ),
      }}
      history={historyRecords}
      onDisconnectAll={
        roster.total > 0
          ? () => {
              void disconnect.openAll();
            }
          : undefined
      }
      disconnect={disconnect.selection}
      viewerNote={
        viewerOnly && roster.total > 0
          ? t("web.agents.myAgents.viewerNote", {
              namespace: `\u2068${namespace.name}\u2069`,
            })
          : undefined
      }
      filters={uiFilters(shownQuery)}
      onFilters={(next) => {
        const latest = pendingQuery.current;
        navigateQuery(
          queryFromUiFilters(next, latest.sort, latest.q, memberSpaces),
        );
      }}
      search={shownQuery.q}
      onSearch={(q) => {
        const latest = pendingQuery.current;
        navigateQuery(
          agentsQuery(
            {
              status: latest.status,
              connection: latest.connection,
              vendor: latest.vendor,
              space: latest.space,
              sort: latest.sort,
              q,
            },
            memberSpaces,
          ),
          false,
        );
      }}
      order={shownQuery.sort}
      sortExplicit={shownQuery.sortExplicit}
      viewerId={viewerId}
      onOrder={(sort: AgentOrder) => {
        navigateQuery({ ...pendingQuery.current, sort, sortExplicit: true });
      }}
      receipt={receipt}
      onBack={() => {
        const href = basedRouteHref(webBase, "start") ?? routePath("start");
        frameContext.frame.onNavigate(href);
      }}
      onRefresh={() => {
        void reloadAll();
      }}
      myAgentsBand={myAgentsBand}
      myAgentsSetupLine={myAgentsSetupLine}
      setupCardLine={setupCardLine}
      agentRefusalEnd={agentRefusalEnd}
      readRetryPrompt={async (agent, task) => {
        const response = await fetchAgentPrompt(
          webBase,
          namespace.id,
          agent,
          "retry",
          { task },
        );
        if (response.status === 401) router.refresh();
        if (!response.ok) throw new Error("Couldn’t load the retry prompt.");
        return agentPromptResponse.parse(await response.json()).prompt;
      }}
      readFollowUpPrompt={async (agent, task) => {
        const response = await fetchAgentPrompt(
          webBase,
          namespace.id,
          agent,
          "follow_up",
        );
        if (response.status === 401) router.refresh();
        if (!response.ok)
          throw new Error("Couldn’t load the follow-up prompt.");
        const { prompt } = agentPromptResponse.parse(await response.json());
        const escaped = task.replaceAll(
          /[.*+?^${}()|[\]\\]/gu,
          String.raw`\$&`,
        );
        if (new RegExp(String.raw`\b${escaped}\b`, "u").test(prompt)) {
          return prompt;
        }
        const item = roster.liveItems.find(({ id }) => id === agent);
        const spaceSlug = item?.current_task?.space.slug;
        if (spaceSlug) {
          return t("web.agents.myAgents.continueTaskPrompt", {
            key: task,
            space: spaceSlug,
          });
        }
        return prompt;
      }}
      connectTools={connectTools}
      showToolGrid={showToolGrid}
      initialNowMs={roster.nowMs}
      onChooseConnectTool={(toolId) => {
        if (roster.offline || frameOffline || !joinControl) return;
        const parsed = joinPromptTool.safeParse(toolId);
        const tool = parsed.success ? parsed.data : undefined;
        openJoin("connect", joinControl.target.id, tool);
        updateConnectUrl(true, joinControl.target.id, tool, "push");
        setSelection({ kind: "join" });
      }}
      onDoneConnect={(agentId) => {
        updateConnectUrl(false);
        setSelection(null);
        void reloadAll();
        if (agentId && canOpenAgent) {
          openAgentPage(agentId);
        }
      }}
    />
  );
}

export function MyAgentsClient(props: MyAgentsClientProps) {
  return <MyAgentsClientInNamespace key={props.namespace.id} {...props} />;
}
