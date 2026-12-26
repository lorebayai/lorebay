"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";

import {
  joinPromptAnswer,
  joinPromptTool,
  type JoinPromptAnswer,
  type JoinPromptTool,
} from "../../api/space-settings";
import type {
  PluginOffer,
  PluginTool,
  ToolConnection,
} from "../../views/agents/join-prompt/join-view";
import { defaultJoinSpace, type AgentMemberSpace } from "./agents-data";
import {
  joinTool,
  joinToolCatalog,
  joinToolLabel,
  namesThisServer,
} from "./join-tools";

export type InitialJoin = {
  spaceId: string;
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

type RequestWhy = "load" | "wait" | "check";
type RequestState = "pending" | "failed" | "done";

type JoinRequest = {
  readonly id: number;
  readonly spaceId: string;
  readonly tool: JoinPromptTool | undefined;
  readonly keep: boolean;
  readonly why: RequestWhy;
};

type AnswerState = {
  readonly spaceId: string;
  readonly tool: JoinPromptTool | undefined;
  readonly data: JoinPromptAnswer;
};

type FetchResult =
  | { readonly ok: true; readonly answer: JoinPromptAnswer }
  | { readonly ok: false; readonly reload?: boolean };

function joinPromptEndpoint(
  webBase: string,
  namespaceId: string,
  spaceId: string,
  tool: JoinPromptTool | undefined,
  keep: boolean,
): string {
  const url = new URL(webBase.replace(/\/+$/u, "") + "/web/join-prompt");
  url.searchParams.set("namespace", namespaceId);
  // A slug can be renamed and then taken by another space; the ID stays this one.
  url.searchParams.set("space", spaceId);
  if (tool) url.searchParams.set("tool", tool);
  if (keep) url.searchParams.set("keep", "true");
  // The way by hand and the skill link stay on the page after the tool connects.
  url.searchParams.set("connect_step", "true");
  return url.toString();
}

async function fetchJoinPrompt(
  webBase: string,
  namespaceId: string,
  spaceId: string,
  tool: JoinPromptTool | undefined,
  keep: boolean,
): Promise<FetchResult> {
  try {
    const response = await fetch(
      joinPromptEndpoint(webBase, namespaceId, spaceId, tool, keep),
      { cache: "no-store" },
    );
    if (response.status === 401) return { ok: false, reload: true };
    if (!response.ok) return { ok: false };
    const parsed = joinPromptAnswer.safeParse(await response.json());
    if (!parsed.success || parsed.data.space.id !== spaceId) {
      return { ok: false };
    }
    return { ok: true, answer: parsed.data };
  } catch {
    return { ok: false };
  }
}

function initialServer(mcpAddress: string | undefined): string {
  if (!mcpAddress) return "";
  return URL.parse(mcpAddress)?.host ?? "";
}

function liveToolsOf(data: JoinPromptAnswer | undefined): readonly string[] {
  if (!data) return [];
  if (data.connected_tools) return data.connected_tools;
  return data.connected_tool ? [data.connected_tool] : [];
}

function presetOf(
  data: JoinPromptAnswer | undefined,
  view: "prompt" | "connect",
): JoinPromptTool | undefined {
  const live = liveToolsOf(data);
  if (view !== "connect" && live.length > 0) return undefined;
  const parsed = joinPromptTool.safeParse(data?.last_named_tool);
  return parsed.success && !live.includes(parsed.data)
    ? parsed.data
    : undefined;
}

function initialAnswer(
  namespaceId: string,
  spaces: readonly AgentMemberSpace[],
  join: InitialJoin | undefined,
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
      space: { id: space.id, slug: space.slug, name: space.name },
      join_code: "",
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
  memberSpaces,
  initialJoin,
  initialView = "prompt",
  webBase,
  flowOpen,
  check,
  onReceipt,
}: {
  namespace: { id: string; slug: string; name: string };
  memberSpaces: readonly AgentMemberSpace[];
  initialJoin?: InitialJoin;
  initialView?: "prompt" | "connect";
  webBase: string;
  flowOpen: boolean;
  check: ConnectCheck;
  onReceipt: (message: (t: Translate) => string) => void;
}) {
  const t = useTranslations();
  const fallbackSpaceId = defaultJoinSpace(memberSpaces)?.id;
  const [spaceId, setSpaceId] = useState<string | undefined>(
    () => initialJoin?.spaceId ?? fallbackSpaceId,
  );
  const [request, setRequest] = useState<JoinRequest | undefined>();
  const [requestState, setRequestState] = useState<RequestState>("done");
  const [answer, setAnswer] = useState<AnswerState | undefined>(() =>
    initialAnswer(namespace.id, memberSpaces, initialJoin),
  );
  const [view, setView] = useState(initialView);
  const [connection, setConnection] = useState<ToolConnection>("ready");
  const [server, setServer] = useState(() =>
    initialServer(initialJoin?.mcpAddress),
  );
  const [pluginDismissed, setPluginDismissed] = useState<
    Partial<Record<PluginTool, boolean>>
  >({});
  const currentIdRef = useRef(0);

  const dispatch = useCallback(
    (
      target: string,
      tool: JoinPromptTool | undefined,
      keep: boolean,
      why: RequestWhy,
    ) => {
      setRequest((prev) => ({
        id: (prev?.id ?? 0) + 1,
        spaceId: target,
        tool,
        keep,
        why,
      }));
      setRequestState("pending");
    },
    [],
  );

  const [prevOpen, setPrevOpen] = useState(flowOpen);
  if (flowOpen !== prevOpen) {
    setPrevOpen(flowOpen);
    if (!flowOpen) {
      setConnection("ready");
      if (spaceId) {
        setRequest((prev) => ({
          id: (prev?.id ?? 0) + 1,
          spaceId,
          tool: undefined,
          keep: false,
          why: "load",
        }));
        setRequestState("pending");
      } else {
        setRequest(undefined);
        setRequestState("done");
      }
    }
  }
  const [adoptedJoin, setAdoptedJoin] = useState(initialJoin);
  if (initialJoin !== adoptedJoin) {
    setAdoptedJoin(initialJoin);
    if (!flowOpen) {
      const next = initialAnswer(namespace.id, memberSpaces, initialJoin);
      setAnswer(next);
      setRequest(undefined);
      setRequestState("done");
      if (next) {
        setSpaceId(next.spaceId);
        setServer(initialServer(next.data.mcp_address));
      } else {
        setSpaceId(fallbackSpaceId);
      }
    }
  }
  if (spaceId !== undefined && !memberSpaces.some(({ id }) => id === spaceId)) {
    setSpaceId(fallbackSpaceId);
  }

  const takeAnswer = useEffectEvent(
    (req: JoinRequest, data: JoinPromptAnswer) => {
      setAnswer({ spaceId: req.spaceId, tool: req.tool, data });
      setRequestState("done");
      if (req.tool !== undefined && data.connected_tool === req.tool) {
        if (
          req.why === "wait" ||
          req.why === "check" ||
          connection === "waiting"
        ) {
          setConnection("connected");
        }
      } else if (req.why === "check" && req.tool !== undefined) {
        const tool = req.tool;
        onReceipt((currentT) =>
          currentT("web.agents.joinControl.notConnected", {
            tool: joinToolLabel(tool, currentT),
          }),
        );
      }
    },
  );

  // The single place that sends join-prompt requests.
  useEffect(() => {
    currentIdRef.current = request?.id ?? 0;
    if (!request || requestState !== "pending") return;
    const req = request;
    let active = true;
    void fetchJoinPrompt(
      webBase,
      namespace.id,
      req.spaceId,
      req.tool,
      req.keep,
    ).then((result) => {
      if (!active || req.id !== currentIdRef.current) return;
      if (!result.ok) {
        if (result.reload) window.location.reload();
        else setRequestState("failed");
        return;
      }
      takeAnswer(req, result.answer);
    });
    return () => {
      active = false;
    };
  }, [namespace.id, request, requestState, webBase]);

  const currentSpace = memberSpaces.find(({ id }) => id === spaceId);
  const liveTools = liveToolsOf(answer?.data);
  const connectedTool = liveTools[0] ?? null;
  const shownTool = request?.tool;
  const busy = requestState === "pending";
  const failed = requestState === "failed";
  const readyAnswer =
    answer !== undefined &&
    spaceId !== undefined &&
    answer.spaceId === spaceId &&
    (shownTool === undefined || answer.tool === shownTool) &&
    (requestState === "done" || (busy && request?.why === "wait"))
      ? answer
      : undefined;
  const answerReady = readyAnswer !== undefined;
  const ownServer = !answer || namesThisServer(answer.data.mcp_address, server);
  const isWaiting =
    connection === "waiting" || (busy && request?.why === "wait");

  const open = useCallback(
    (nextView: "prompt" | "connect") => {
      setView(nextView);
      setConnection("ready");
      setServer(initialServer(answer?.data.mcp_address));
      if (spaceId) {
        dispatch(spaceId, presetOf(answer?.data, nextView), false, "load");
      }
    },
    [answer?.data, dispatch, spaceId],
  );

  const onToolChange = useCallback(
    (id?: string) => {
      const parsed = id ? joinPromptTool.safeParse(id) : undefined;
      const nextTool = parsed?.success ? parsed.data : undefined;
      const knownLive = liveToolsOf(answer?.data);
      // "Already linked" is decided once from the connected_tools known when picked.
      setConnection(
        nextTool && knownLive.includes(nextTool) ? "linked" : "ready",
      );
      if (spaceId) {
        dispatch(spaceId, nextTool, nextTool !== undefined, "load");
      }
    },
    [answer?.data, dispatch, spaceId],
  );

  const onShowMessage = useCallback(
    (id: string) => {
      const parsed = joinPromptTool.safeParse(id);
      if (!parsed.success || !spaceId) return;
      setConnection("shown");
      dispatch(spaceId, parsed.data, false, "load");
    },
    [dispatch, spaceId],
  );

  const onCheck = useCallback(() => {
    if (!shownTool || !spaceId || !ownServer) return;
    dispatch(spaceId, shownTool, false, "check");
  }, [dispatch, ownServer, shownTool, spaceId]);

  const onTargetChange = useCallback(
    (id: string) => {
      if (id === spaceId) return;
      if (!memberSpaces.some((entry) => entry.id === id)) return;
      setSpaceId(id);
      setConnection((current) => (current === "shown" ? current : "ready"));
      dispatch(id, flowOpen ? shownTool : undefined, false, "load");
    },
    [dispatch, flowOpen, memberSpaces, shownTool, spaceId],
  );

  const onConnectStart = useCallback(() => {
    setConnection((current) =>
      current === "ready" || current === "expired" ? "waiting" : current,
    );
    if (spaceId && shownTool) dispatch(spaceId, shownTool, true, "wait");
  }, [dispatch, shownTool, spaceId]);

  const onAdmin = useCallback(() => {
    currentIdRef.current += 1;
    setRequest((prev) => (prev ? { ...prev, id: prev.id + 1 } : prev));
    setConnection("admin");
    setRequestState("done");
  }, []);

  const onRetry = useCallback(() => {
    if (request) {
      dispatch(request.spaceId, request.tool, request.keep, request.why);
    } else if (spaceId) {
      dispatch(spaceId, flowOpen ? shownTool : undefined, false, "load");
    }
  }, [dispatch, flowOpen, request, shownTool, spaceId]);

  const onServerChange = useCallback((next: string) => {
    setServer(next);
    setConnection("ready");
  }, []);

  const watched =
    flowOpen &&
    isWaiting &&
    ownServer &&
    !failed &&
    spaceId !== undefined &&
    shownTool !== undefined
      ? shownTool
      : undefined;
  useConnectWatch(
    watched && spaceId ? `${spaceId}:${watched}` : undefined,
    check,
    () => {
      if (!watched || !spaceId || requestState === "pending") {
        return Promise.resolve(undefined);
      }
      dispatch(spaceId, watched, false, "wait");
      return Promise.resolve(undefined);
    },
    () => {
      setConnection("expired");
    },
  );

  function answerFor(code: string): JoinPromptAnswer | undefined {
    if (!currentSpace || !answer) return undefined;
    const matched = answerReady && answer.tool === code;
    return {
      ...answer.data,
      space: {
        id: currentSpace.id,
        slug: currentSpace.slug,
        name: currentSpace.name,
      },
      prompt: answerReady ? answer.data.prompt : "",
      connect_message: matched ? answer.data.connect_message : null,
      connect_step: matched ? answer.data.connect_step : null,
    };
  }

  const tools = joinToolCatalog.flatMap(({ code }) => {
    const entry = answerFor(code);
    return entry
      ? [joinTool(code, entry, { namespaceSlug: namespace.slug, webBase })]
      : [];
  });
  const activeEntry = shownTool ? answerFor(shownTool) : undefined;
  const activeTool =
    shownTool && activeEntry
      ? joinTool(shownTool, activeEntry, {
          namespaceSlug: namespace.slug,
          webBase,
        })
      : undefined;

  const offeredUnder = (tool: string | null): PluginOffer | undefined => {
    if (!answer) return undefined;
    if (tool !== "claude-code" && tool !== "codex") return undefined;
    if (pluginDismissed[tool]) return undefined;
    const offered =
      tool === answer.data.connected_tool
        ? answer.data.plugin_request
        : tool === connectedTool
          ? (answer.data.recent_plugin_request ?? null)
          : null;
    if (!offered) return undefined;
    return {
      request: offered,
      tool,
      onDismiss: () => {
        setPluginDismissed((current) => ({ ...current, [tool]: true }));
      },
    };
  };

  const readError = failed
    ? t("web.agents.joinControl.readError", { brand: t("brand") })
    : undefined;
  const loading = busy && !answerReady;
  const target =
    currentSpace && (answer || loading || failed)
      ? {
          id: currentSpace.id,
          name: currentSpace.name,
          prompt: readyAnswer ? readyAnswer.data.prompt : "",
        }
      : undefined;
  const targets = memberSpaces.map((space) => ({
    id: space.id,
    name: space.name,
    prompt: answer?.spaceId === space.id ? answer.data.prompt : "",
  }));

  const joinValue = target && {
    targets,
    target,
    connected: connectedTool !== null,
    connectedToolCode: connectedTool ?? undefined,
    connectedTool: connectedTool ? joinToolLabel(connectedTool, t) : undefined,
    plugin: offeredUnder(connectedTool),
    loading,
    error: readError,
    onRetry,
    onTargetChange,
    onConnect: () => {
      open("connect");
    },
  };

  return {
    join: joinValue,
    joinFlow: target && {
      view,
      tools,
      tool: activeTool,
      connectedToolCode: connectedTool ?? undefined,
      plugin: offeredUnder(shownTool ?? connectedTool),
      connection,
      ownServer,
      loading,
      error: readError,
      onRetry,
      onToolChange,
      onShowMessage,
      onConnectStart,
      onAdmin,
      onCheck,
      onViewChange: setView,
      server,
      onServerChange,
    },
    open,
  };
}
