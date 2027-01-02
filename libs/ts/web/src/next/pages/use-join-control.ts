"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
} from "react";

import {
  joinPromptTool,
  type ToolConnectAnswer,
  type JoinPromptTool,
} from "../../api/space-settings";
import type {
  JoinedAgent,
  JoinTarget,
  PluginOffer,
  PluginTool,
  ToolConnection,
} from "../../views/agents/join-prompt/join-view";
import {
  defaultJoinSpace,
  harnessFor,
  toneFor,
  type AgentMemberSpace,
} from "./agents-data";
import { readUnfilteredAgents } from "./use-agent-roster";

function strictPluginTool(signIn: {
  vendor: { code: string | null };
  tool: { software_id: string | null };
}): PluginTool | undefined {
  const softwareId = signIn.tool.software_id;
  if (softwareId) {
    return softwareId === "claude-code" || softwareId === "codex"
      ? softwareId
      : undefined;
  }
  return signIn.vendor.code === "codex" ? "codex" : undefined;
}
import {
  joinTool,
  joinToolCatalog,
  joinToolLabel,
  namesThisServer,
} from "./join-tools";
import { useJoinRequest, type AnswerState } from "./use-join-request";

export type InitialJoin = {
  spaceId: string;
  account?: boolean;
  prompt: string;
  mcpAddress: string;
  connectedTool: string | null;
  connectedTools?: readonly string[];
  lastTool: string | null;
  pluginRequest: string | null;
};

export type ConnectCheck = {
  checkIntervalSeconds: number;
  checkDurationSeconds: number;
};

type WaitState = "idle" | "waiting" | "expired" | "admin";

const serverHost = (addr?: string) =>
  addr ? (URL.parse(addr)?.host ?? "") : "";

function liveToolsOf(data?: ToolConnectAnswer): readonly string[] {
  if (!data) return [];
  return (
    data.connected_tools ?? (data.connected_tool ? [data.connected_tool] : [])
  );
}

function presetOf(
  data: ToolConnectAnswer | undefined,
  remembered: string | null,
  view: "prompt" | "connect",
  explicit?: JoinPromptTool,
): JoinPromptTool | undefined {
  if (explicit) return explicit;
  const live = liveToolsOf(data);
  const parsed = joinPromptTool.safeParse(remembered);
  if (parsed.success && (view !== "connect" || !live.includes(parsed.data))) {
    return parsed.data;
  }
  const firstLive = joinPromptTool.safeParse(live[0]);
  if (firstLive.success) return firstLive.data;
  return joinToolCatalog[0]?.code;
}

function initialAnswer(
  namespaceId: string,
  spaces: readonly Pick<AgentMemberSpace, "id" | "slug" | "name">[],
  join?: InitialJoin,
): AnswerState | undefined {
  const space = join && spaces.find(({ id }) => id === join.spaceId);
  if (!join || !space) return undefined;
  const connectedTools =
    join.connectedTools ?? (join.connectedTool ? [join.connectedTool] : []);
  return {
    spaceId: join.spaceId,
    tool: undefined,
    data: {
      namespace: { id: namespaceId },
      space: join.account ? undefined : { id: space.id },
      mcp_address: join.mcpAddress,
      prompt: join.prompt,
      connect_message: null,
      connect_step: null,
      connected_tool: connectedTools[0] ?? null,
      connected_tools: [...connectedTools],
      last_named_tool: join.lastTool,
      plugin_request: join.pluginRequest,
    },
  };
}

function targetsFor(
  spaces: readonly Pick<AgentMemberSpace, "id" | "slug" | "name">[],
  answer?: AnswerState,
): JoinTarget[] {
  return spaces.map(({ id, name }) => ({
    id,
    name,
    prompt:
      answer?.spaceId === id ? (answer.data.prompt ?? undefined) : undefined,
  }));
}

/**
 * Looks for a tool's connection on a timer and on return while one is waited
 * for, then gives up. `look` answers with what to do, unless the wait has ended.
 */
export function useConnectWatch(
  waitingFor: string | undefined,
  { checkIntervalSeconds, checkDurationSeconds }: ConnectCheck,
  look: () => Promise<(() => void) | undefined>,
  giveUp: () => void,
) {
  const lookNow = useEffectEvent(look);
  const stop = useEffectEvent(giveUp);
  useEffect(() => {
    if (!waitingFor) return;
    let current = true;
    let reading = false;
    const wake = async () => {
      if (reading || document.visibilityState !== "visible") return;
      reading = true;
      const found = await lookNow();
      reading = false;
      if (current) found?.();
    };
    const onWake = () => void wake();
    const interval = window.setInterval(onWake, checkIntervalSeconds * 1000);
    const deadline = window.setTimeout(() => {
      stop();
    }, checkDurationSeconds * 1000);
    window.addEventListener("focus", onWake);
    document.addEventListener("visibilitychange", onWake);
    return () => {
      current = false;
      window.clearInterval(interval);
      window.clearTimeout(deadline);
      window.removeEventListener("focus", onWake);
      document.removeEventListener("visibilitychange", onWake);
    };
  }, [checkDurationSeconds, checkIntervalSeconds, waitingFor]);
}

export function useJoinControl({
  namespace,
  memberSpaces: memberships,
  initialJoin,
  initialView = "prompt",
  initialTool,
  webBase,
  flowOpen,
  check,
  onReceipt,
}: {
  namespace: { id: string; slug: string; name: string };
  memberSpaces: readonly AgentMemberSpace[];
  initialJoin?: InitialJoin;
  initialView?: "prompt" | "connect";
  initialTool?: JoinPromptTool;
  webBase: string;
  flowOpen: boolean;
  check: ConnectCheck;
  onReceipt: (message: (t: Translate) => string) => void;
}) {
  const accountSpace = useMemo(
    () => ({ id: namespace.id, slug: namespace.slug, name: namespace.name }),
    [namespace.id, namespace.name, namespace.slug],
  );
  const cardSpaces = useMemo(
    () => (initialJoin?.account ? [accountSpace] : memberships),
    [accountSpace, initialJoin?.account, memberships],
  );
  const t = useTranslations();
  const fallbackSpaceId = defaultJoinSpace(memberships)?.id;
  const startSpaceId = initialJoin?.spaceId ?? fallbackSpaceId;
  const [cardSpaceId, setCardSpaceId] = useState(startSpaceId);
  const [rememberedTool, setRememberedTool] = useState<string | null>(
    () => initialJoin?.lastTool ?? null,
  );
  const [panelSpaceId, setPanelSpaceId] = useState(() =>
    flowOpen ? startSpaceId : undefined,
  );
  const [view, setView] = useState(initialView);
  const [attempt, setAttempt] = useState<JoinPromptTool | undefined>();
  const [shown, setShown] = useState(false);
  const [waiting, setWaiting] = useState<WaitState>("idle");
  const [server, setServer] = useState(() =>
    serverHost(initialJoin?.mcpAddress),
  );
  const [pluginDismissed, setPluginDismissed] = useState<
    Partial<Record<PluginTool, boolean>>
  >({});
  const [prevOpen, setPrevOpen] = useState(flowOpen);
  const [openSeq, setOpenSeq] = useState(0);
  const [watchRun, setWatchRun] = useState(0);
  const [flowAccountMode, setFlowAccountMode] = useState(() =>
    Boolean(initialJoin?.account),
  );
  const [joinedState, setJoinedState] = useState<{
    key: string;
    agent: JoinedAgent;
  } | null>(null);
  const accountMode = flowOpen
    ? flowAccountMode
    : Boolean(initialJoin?.account);
  const panelSpaces = useMemo(
    () => (accountMode ? [accountSpace] : memberships),
    [accountMode, accountSpace, memberships],
  );

  const cardReq = useJoinRequest({
    namespaceId: namespace.id,
    webBase,
    account: initialJoin?.account,
    initialAnswer: () => initialAnswer(namespace.id, cardSpaces, initialJoin),
  });

  const panelReq = useJoinRequest({
    namespaceId: namespace.id,
    webBase,
    account: accountMode,
    initialRequest: () => {
      if (!flowOpen || !startSpaceId) return undefined;
      const seed = initialAnswer(namespace.id, panelSpaces, initialJoin);
      return {
        id: 1,
        spaceId: startSpaceId,
        tool: presetOf(
          seed?.data,
          initialJoin?.lastTool ?? null,
          initialView,
          initialTool,
        ),
        keep: false,
        why: "load",
      };
    },
    onAnswer: (req, data) => {
      if (req.keep) setRememberedTool(data.last_named_tool);
      if (
        req.why === "check" &&
        req.tool !== undefined &&
        data.connected_tool !== req.tool
      ) {
        const tool = req.tool;
        onReceipt((currentT) =>
          currentT("web.connectAi.control.notConnected", {
            tool: joinToolLabel(tool, currentT),
          }),
        );
      }
    },
  });

  const [adoptedJoin, setAdoptedJoin] = useState(initialJoin);
  if (initialJoin !== adoptedJoin) {
    setAdoptedJoin(initialJoin);
    setRememberedTool(initialJoin?.lastTool ?? null);
    const next = initialAnswer(namespace.id, cardSpaces, initialJoin);
    const keepSpace =
      cardSpaceId !== undefined &&
      cardSpaces.some(({ id }) => id === cardSpaceId);
    if (next && keepSpace && cardSpaceId !== next.spaceId) {
      cardReq.send(cardSpaceId, undefined, false, "load");
    } else {
      cardReq.replace(next);
      setCardSpaceId(next ? next.spaceId : fallbackSpaceId);
    }
  }
  if (flowOpen !== prevOpen) {
    setPrevOpen(flowOpen);
    setJoinedState(null);
    if (flowOpen) {
      setOpenSeq((seq) => seq + 1);
      setFlowAccountMode(Boolean(initialJoin?.account));
    } else {
      setFlowAccountMode(false);
      panelReq.clear();
      setPanelSpaceId(undefined);
      setAttempt(undefined);
      setShown(false);
      setWaiting("idle");
    }
  }
  if (
    cardSpaceId !== undefined &&
    !cardSpaces.some(({ id }) => id === cardSpaceId)
  ) {
    setCardSpaceId(fallbackSpaceId);
    if (fallbackSpaceId)
      cardReq.send(fallbackSpaceId, undefined, false, "load");
    else cardReq.clear();
  }
  if (
    flowOpen &&
    !flowAccountMode &&
    joinedState === null &&
    panelSpaceId !== undefined &&
    !panelSpaces.some(({ id }) => id === panelSpaceId)
  ) {
    setPanelSpaceId(fallbackSpaceId);
    setAttempt(undefined);
    setWaiting("idle");
    if (fallbackSpaceId)
      panelReq.send(fallbackSpaceId, panelReq.request?.tool, false, "load");
    else panelReq.clear();
  }

  const readError = t("web.connectAi.control.readError", {
    brand: t("brand"),
  });
  const gettingMessage = t("web.connectAi.status.gettingMessage");
  const tryAgain = t("web.connectAi.status.tryAgain");

  const cardSpace = cardSpaces.find(({ id }) => id === cardSpaceId);
  const cardConnectedTool = liveToolsOf(cardReq.answer?.data)[0] ?? null;
  const cardReady =
    cardReq.state === "done" &&
    cardReq.answer &&
    cardReq.answer.spaceId === cardSpaceId
      ? cardReq.answer
      : undefined;
  const cardLoading = cardReq.state === "pending" && !cardReady;
  const cardError = cardReq.state === "failed" ? readError : undefined;

  const panelSpace =
    panelSpaces.find(({ id }) => id === panelSpaceId) ??
    (joinedState !== null && panelSpaceId !== undefined
      ? { id: panelSpaceId, slug: "", name: joinedState.agent.spaceName }
      : undefined);
  const panelTool = panelReq.request?.tool;
  const panelBusy = panelReq.state === "pending";
  const panelFailed = panelReq.state === "failed";
  const panelReady =
    panelReq.answer &&
    panelSpaceId !== undefined &&
    panelReq.answer.spaceId === panelSpaceId &&
    (panelTool === undefined || panelReq.answer.tool === panelTool) &&
    (panelReq.state === "done" ||
      (panelBusy && panelReq.request?.why === "wait"))
      ? panelReq.answer
      : undefined;
  const panelLoading = panelBusy && !panelReady;
  const panelError = panelFailed ? readError : undefined;
  const panelData = panelReq.answer?.data ?? cardReq.answer?.data;
  const panelLiveTools = liveToolsOf(panelData);
  const panelConnectedTool = panelLiveTools[0] ?? null;
  const ownServer =
    !panelData || namesThisServer(panelData.mcp_address, server);
  const panelConnected =
    ownServer && panelTool !== undefined && panelLiveTools.includes(panelTool);

  // Derived from the answer and this panel's attempt (never set "linked"/"connected" by hand).
  const connection: ToolConnection = shown
    ? "shown"
    : panelConnected
      ? attempt === panelTool
        ? "connected"
        : "linked"
      : waiting === "admin" || waiting === "waiting" || waiting === "expired"
        ? waiting
        : "ready";

  const startPanel = useCallback(
    (
      nextView: "prompt" | "connect",
      targetSpaceId?: string,
      tool?: JoinPromptTool,
    ) => {
      const target = targetSpaceId ?? cardSpaceId;
      const seed = cardReq.answer?.data;
      const picked = presetOf(seed, rememberedTool, nextView, tool);
      setView(nextView);
      setJoinedState(null);
      setOpenSeq((seq) => seq + 1);
      setFlowAccountMode(
        Boolean(initialJoin?.account) && target === namespace.id,
      );
      setPanelSpaceId(target);
      setAttempt(undefined);
      setShown(false);
      setWaiting("idle");
      setServer(serverHost(seed?.mcp_address));
      if (target) panelReq.send(target, picked, tool !== undefined, "load");
      else panelReq.clear();
    },
    [
      cardReq.answer?.data,
      cardSpaceId,
      initialJoin?.account,
      namespace.id,
      panelReq,
      rememberedTool,
    ],
  );
  const onCardTargetChange = useCallback(
    (id: string) => {
      if (id === cardSpaceId || !cardSpaces.some((e) => e.id === id)) return;
      setCardSpaceId(id);
      cardReq.send(id, undefined, false, "load");
    },
    [cardReq, cardSpaceId, cardSpaces],
  );
  const onPanelTargetChange = useCallback(
    (id: string) => {
      if (id === panelSpaceId || !panelSpaces.some((e) => e.id === id)) return;
      setPanelSpaceId(id);
      setAttempt(undefined);
      if (!shown) setWaiting("idle");
      panelReq.send(id, panelTool, false, "load");
    },
    [panelSpaces, panelReq, panelSpaceId, panelTool, shown],
  );
  const onToolChange = useCallback(
    (id?: string) => {
      const parsed = id ? joinPromptTool.safeParse(id) : undefined;
      const nextTool = parsed?.success ? parsed.data : undefined;
      setAttempt(undefined);
      setShown(false);
      setWaiting("idle");
      if (panelSpaceId)
        panelReq.send(panelSpaceId, nextTool, nextTool !== undefined, "load");
    },
    [panelReq, panelSpaceId],
  );
  const onShowMessage = useCallback(
    (id: string) => {
      const parsed = joinPromptTool.safeParse(id);
      if (!parsed.success || !panelSpaceId) return;
      setShown(true);
      setAttempt(undefined);
      setWaiting("idle");
      panelReq.send(panelSpaceId, parsed.data, false, "load");
    },
    [panelReq, panelSpaceId],
  );
  const onConnectStart = useCallback(() => {
    if (!panelSpaceId || !panelTool) return;
    setWatchRun((run) => run + 1);
    if (shown) {
      panelReq.send(panelSpaceId, panelTool, true, "load");
      return;
    }
    setAttempt(panelTool);
    setWaiting("waiting");
    panelReq.send(panelSpaceId, panelTool, true, "wait");
  }, [panelReq, panelSpaceId, panelTool, shown]);
  const onCheck = useCallback(() => {
    if (!panelTool || !panelSpaceId || !ownServer) return;
    setWatchRun((run) => run + 1);
    setAttempt(panelTool);
    panelReq.send(panelSpaceId, panelTool, false, "check");
  }, [ownServer, panelReq, panelSpaceId, panelTool]);
  const onWatchJoin = useCallback(() => {
    setWatchRun((run) => run + 1);
  }, []);
  const onAdmin = useCallback(() => {
    panelReq.cancel();
    setWaiting("admin");
  }, [panelReq]);
  const onServerChange = useCallback((next: string) => {
    setServer(next);
    setAttempt(undefined);
    setWaiting("idle");
  }, []);

  const watched =
    flowOpen &&
    waiting === "waiting" &&
    !panelConnected &&
    ownServer &&
    !panelFailed &&
    panelSpaceId !== undefined &&
    panelTool !== undefined
      ? panelTool
      : undefined;
  useConnectWatch(
    watched && panelSpaceId ? `${panelSpaceId}:${watched}` : undefined,
    check,
    () => {
      if (watched && panelSpaceId && !panelBusy)
        panelReq.send(panelSpaceId, watched, false, "wait");
      return Promise.resolve(undefined);
    },
    () => {
      setWaiting("expired");
    },
  );

  const answerFor = (code: string): ToolConnectAnswer | undefined => {
    if (!panelSpace || !panelData) return undefined;
    const matched = panelReady !== undefined && panelReady.tool === code;
    return {
      ...panelData,
      space: accountMode ? undefined : { id: panelSpace.id },
      prompt: panelReady ? panelReady.data.prompt : "",
      connect_message: matched ? panelReady.data.connect_message : null,
      connect_step: matched ? panelReady.data.connect_step : null,
      connect_note: matched ? panelReady.data.connect_note : undefined,
    };
  };
  const tools = joinToolCatalog.flatMap(({ code }) => {
    const entry = answerFor(code);
    return entry
      ? [joinTool(code, entry, { namespaceSlug: namespace.slug, webBase, t })]
      : [];
  });
  const activeEntry = panelTool ? answerFor(panelTool) : undefined;
  const activeTool =
    panelTool && activeEntry
      ? joinTool(panelTool, activeEntry, {
          namespaceSlug: namespace.slug,
          webBase,
          t,
        })
      : undefined;

  const offeredUnder = (
    data: ToolConnectAnswer | undefined,
    recent: string | null,
    tool: string | null,
  ): PluginOffer | undefined => {
    if (!data || (tool !== "claude-code" && tool !== "codex")) return undefined;
    if (pluginDismissed[tool]) return undefined;
    const offered =
      tool === data.connected_tool
        ? data.plugin_request
        : tool === recent
          ? (data.recent_plugin_request ?? null)
          : null;
    return offered
      ? {
          request: offered,
          tool,
          onDismiss: () => {
            setPluginDismissed((cur) => ({ ...cur, [tool]: true }));
          },
        }
      : undefined;
  };

  const labelFor = (code: string | null) =>
    code ? joinToolLabel(code, t) : undefined;
  const cardTarget =
    cardSpace && (cardReq.answer || cardLoading || cardError)
      ? {
          id: cardSpace.id,
          name: cardSpace.name,
          prompt: cardReady?.data.prompt ?? undefined,
        }
      : undefined;
  const panelTarget =
    panelSpace && (panelData || panelLoading || panelError)
      ? {
          id: panelSpace.id,
          name: panelSpace.name,
          prompt: panelReady?.data.prompt ?? undefined,
        }
      : undefined;

  const baselineRef = useRef<{ key: string; set: Set<string> } | null>(null);
  const panelSpaceNameRef = useRef<string | undefined>(panelSpace?.name);
  useEffect(() => {
    panelSpaceNameRef.current = panelSpace?.name;
  }, [panelSpace?.name]);
  const joinKey =
    flowOpen && ownServer && (accountMode || panelSpaceId !== undefined)
      ? `${String(openSeq)}:${namespace.id}:${accountMode ? "account" : (panelSpaceId ?? "")}`
      : undefined;
  const activeJoined =
    joinKey && joinedState?.key === joinKey ? joinedState.agent : undefined;
  useEffect(() => {
    if (!joinKey || (!accountMode && !panelSpaceId) || activeJoined) return;
    let stopped = false;
    let expired = false;
    const isStopped = () => stopped || expired;
    const ms = Math.max(2000, check.checkIntervalSeconds * 1000);
    const maxMs = Math.max(ms, check.checkDurationSeconds * 1000);
    const spaceId = panelSpaceId;
    const poll = async () => {
      if (isStopped() || document.visibilityState !== "visible") return;
      try {
        const items = await readUnfilteredAgents(webBase, namespace.id);
        if (isStopped()) return;
        const live = items.filter((item) => item.disconnected === null);
        if (baselineRef.current?.key !== joinKey) {
          baselineRef.current = {
            key: joinKey,
            set: new Set(
              accountMode
                ? live.map((item) => item.id)
                : live.flatMap((item) =>
                    item.spaces.map((space) => `${item.id}:${space.id}`),
                  ),
            ),
          };
          return;
        }
        const baseline = baselineRef.current.set;
        const match = accountMode
          ? live.find((item) => !baseline.has(item.id))
          : spaceId
            ? live.find(
                (item) =>
                  item.spaces.some((space) => space.id === spaceId) &&
                  !baseline.has(`${item.id}:${spaceId}`),
              )
            : undefined;
        if (!match) return;
        const pluginEntry = match.sign_ins.reduce<
          { request: string; tool: PluginTool } | undefined
        >((found, signIn) => {
          if (found || !signIn.plugin_request) return found;
          const tool = strictPluginTool(signIn);
          return tool ? { request: signIn.plugin_request, tool } : undefined;
        }, undefined);
        const matchedSpace = accountMode
          ? match.spaces[0]
          : match.spaces.find((space) => space.id === spaceId);
        const spaceName =
          matchedSpace?.name ??
          (accountMode ? "" : (panelSpaceNameRef.current ?? ""));
        setJoinedState({
          key: joinKey,
          agent: {
            agentId: match.id,
            agentName: match.name,
            spaceId: matchedSpace?.id,
            spaceName,
            harness: harnessFor(match),
            tone: toneFor(match.id),
            plugin: pluginEntry
              ? {
                  request: pluginEntry.request,
                  tool: pluginEntry.tool,
                  onDismiss: () => {
                    setPluginDismissed((cur) => ({
                      ...cur,
                      [pluginEntry.tool]: true,
                    }));
                  },
                }
              : undefined,
          },
        });
      } catch {
        // Ignore transient poll errors; next tick retries.
      }
    };
    const onWake = () => {
      void poll();
    };
    void poll();
    const id = window.setInterval(() => {
      void poll();
    }, ms);
    const deadline = window.setTimeout(() => {
      expired = true;
      window.clearInterval(id);
      window.removeEventListener("focus", onWake);
      document.removeEventListener("visibilitychange", onWake);
    }, maxMs);
    window.addEventListener("focus", onWake);
    document.addEventListener("visibilitychange", onWake);
    return () => {
      stopped = true;
      window.clearInterval(id);
      window.clearTimeout(deadline);
      window.removeEventListener("focus", onWake);
      document.removeEventListener("visibilitychange", onWake);
    };
  }, [
    joinKey,
    watchRun,
    accountMode,
    panelSpaceId,
    activeJoined,
    check.checkIntervalSeconds,
    check.checkDurationSeconds,
    webBase,
    namespace.id,
  ]);

  return {
    activeToolCode: panelTool,
    activeSpaceId: panelSpaceId,
    join: cardTarget && {
      targets: targetsFor(cardSpaces, cardReq.answer),
      target: cardTarget,
      inSpace: !initialJoin?.account,
      connected: cardConnectedTool !== null,
      connectedToolCode: cardConnectedTool ?? undefined,
      connectedTool: labelFor(cardConnectedTool),
      plugin: offeredUnder(
        cardReq.answer?.data,
        cardConnectedTool,
        cardConnectedTool,
      ),
      loading: cardLoading,
      loadingLabel: gettingMessage,
      error: cardError,
      retryLabel: tryAgain,
      onRetry: cardReq.retry,
      onTargetChange: onCardTargetChange,
      onConnect: () => {
        startPanel("connect", cardSpaceId);
      },
    },
    joinFlow: panelTarget && {
      targets: targetsFor(panelSpaces, panelReq.answer),
      target: panelTarget,
      inSpace: !accountMode,
      joined: activeJoined,
      connected: panelConnectedTool !== null,
      connectedToolCode: panelConnectedTool ?? undefined,
      connectedTool: labelFor(panelConnectedTool),
      view,
      tools,
      tool: activeTool,
      plugin: offeredUnder(
        panelData,
        panelConnectedTool,
        panelTool ?? panelConnectedTool,
      ),
      connection,
      ownServer,
      loading: panelLoading,
      loadingLabel: gettingMessage,
      error: panelError,
      retryLabel: tryAgain,
      onRetry: panelReq.retry,
      onTargetChange: onPanelTargetChange,
      onToolChange,
      onShowMessage,
      onConnectStart,
      onAdmin,
      onCheck,
      onWatchJoin,
      onViewChange: setView,
      server,
      onServerChange,
    },
    open: startPanel,
  };
}
