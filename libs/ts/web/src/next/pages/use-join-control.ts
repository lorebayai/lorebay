"use client";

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

type ToolUse = "keep" | "look";

type AnswerState = {
  readonly spaceId: string;
  readonly tool: JoinPromptTool | undefined;
  readonly data: JoinPromptAnswer;
};

type FetchResult =
  | { readonly ok: true; readonly answer: JoinPromptAnswer }
  | { readonly ok: false; readonly reload?: boolean };

const joinPromptReadError =
  "Lorebay couldn’t check that tool right now. Try again.";

function joinPromptEndpoint(
  webBase: string,
  namespaceId: string,
  spaceId: string,
  tool: JoinPromptTool | undefined,
  use: ToolUse,
): string {
  const url = new URL(webBase.replace(/\/+$/u, "") + "/web/join-prompt");
  url.searchParams.set("namespace", namespaceId);
  // A slug can be renamed and then taken by another space; the ID stays this one.
  url.searchParams.set("space", spaceId);
  if (tool) url.searchParams.set("tool", tool);
  if (use === "keep") url.searchParams.set("keep", "true");
  // The way by hand and the skill link stay on the page after the tool connects.
  url.searchParams.set("connect_step", "true");
  return url.toString();
}

async function fetchJoinPrompt(
  webBase: string,
  namespaceId: string,
  spaceId: string,
  tool: JoinPromptTool | undefined,
  use: ToolUse,
): Promise<FetchResult> {
  try {
    const response = await fetch(
      joinPromptEndpoint(webBase, namespaceId, spaceId, tool, use),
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
  onReceipt: (message: string) => void;
}) {
  const fallbackSpaceId = defaultJoinSpace(memberSpaces)?.id;
  const [spaceId, setSpaceId] = useState<string | undefined>(
    () => initialJoin?.spaceId ?? fallbackSpaceId,
  );
  const [pick, setPick] = useState<JoinPromptTool | undefined>();
  const [answer, setAnswer] = useState<AnswerState | undefined>(() =>
    initialAnswer(namespace.id, memberSpaces, initialJoin),
  );
  const [view, setView] = useState(initialView);
  const [connection, setConnection] = useState<ToolConnection>("ready");
  const [server, setServer] = useState(() =>
    initialServer(initialJoin?.mcpAddress),
  );
  const [failed, setFailed] = useState(false);
  const [pluginDismissed, setPluginDismissed] = useState<
    Partial<Record<PluginTool, boolean>>
  >({});
  const seq = useRef(0);
  const lastUse = useRef<ToolUse>("look");

  const [prevOpen, setPrevOpen] = useState(flowOpen);
  if (flowOpen !== prevOpen) {
    setPrevOpen(flowOpen);
    if (!flowOpen) {
      setPick(undefined);
      setFailed(false);
      setConnection("ready");
    }
  }
  const [adoptedJoin, setAdoptedJoin] = useState(initialJoin);
  if (initialJoin !== adoptedJoin) {
    setAdoptedJoin(initialJoin);
    if (!flowOpen) {
      const next = initialAnswer(namespace.id, memberSpaces, initialJoin);
      setAnswer(next);
      setFailed(false);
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
  useEffect(() => {
    if (!flowOpen) seq.current += 1;
  }, [flowOpen]);

  const currentSpace = memberSpaces.find(({ id }) => id === spaceId);
  const liveTools = liveToolsOf(answer?.data);
  const connectedTool = liveTools[0] ?? null;
  const shownTool = pick ?? presetOf(answer?.data, view);
  const spaceMatches =
    answer !== undefined && spaceId !== undefined && answer.spaceId === spaceId;
  const answerMatches =
    spaceMatches && (shownTool === undefined || answer.tool === shownTool);
  const ownServer = !answer || namesThisServer(answer.data.mcp_address, server);
  const connectedHere =
    ownServer &&
    answerMatches &&
    shownTool !== undefined &&
    answer.data.connected_tool === shownTool;
  const shownConnection: ToolConnection =
    connectedHere && connection !== "connected" && connection !== "shown"
      ? "linked"
      : connection;

  const send = useCallback(
    (
      target: string,
      tool: JoinPromptTool | undefined,
      use: ToolUse,
      onAnswer?: (data: JoinPromptAnswer) => void,
    ) => {
      const request = ++seq.current;
      lastUse.current = use;
      setFailed(false);
      void fetchJoinPrompt(webBase, namespace.id, target, tool, use).then(
        (result) => {
          if (request !== seq.current) return;
          if (!result.ok) {
            if (result.reload) window.location.reload();
            else setFailed(true);
            return;
          }
          setAnswer({ spaceId: target, tool, data: result.answer });
          onAnswer?.(result.answer);
        },
      );
    },
    [namespace.id, webBase],
  );

  // Opening a preset whose message isn't in `answer` yet loads it once.
  const loadTarget =
    flowOpen &&
    ownServer &&
    !failed &&
    spaceId !== undefined &&
    shownTool !== undefined &&
    !answerMatches
      ? { spaceId, tool: shownTool }
      : undefined;
  const loadSpaceId = loadTarget?.spaceId;
  const loadTool = loadTarget?.tool;
  useEffect(() => {
    if (!loadSpaceId || !loadTool) return;
    const request = ++seq.current;
    lastUse.current = "look";
    let current = true;
    const stale = () => !current || request !== seq.current;
    void fetchJoinPrompt(
      webBase,
      namespace.id,
      loadSpaceId,
      loadTool,
      "look",
    ).then((result) => {
      if (stale()) return;
      if (!result.ok) {
        if (result.reload) window.location.reload();
        else setFailed(true);
        return;
      }
      setAnswer({
        spaceId: loadSpaceId,
        tool: loadTool,
        data: result.answer,
      });
    });
    return () => {
      current = false;
    };
  }, [loadSpaceId, loadTool, namespace.id, webBase]);

  const open = useCallback(
    (nextView: "prompt" | "connect") => {
      setView(nextView);
      setPick(undefined);
      setFailed(false);
      setConnection("ready");
      setServer(initialServer(answer?.data.mcp_address));
      if (spaceId) {
        send(spaceId, presetOf(answer?.data, nextView), "look");
      }
    },
    [answer?.data, send, spaceId],
  );

  const onToolChange = useCallback(
    (id?: string) => {
      const parsed = id ? joinPromptTool.safeParse(id) : undefined;
      const nextPick = parsed?.success ? parsed.data : undefined;
      setPick(nextPick);
      setConnection("ready");
      if (spaceId) {
        send(spaceId, nextPick, nextPick ? "keep" : "look");
      }
    },
    [send, spaceId],
  );

  const onShowMessage = useCallback(
    (id: string) => {
      const parsed = joinPromptTool.safeParse(id);
      if (!parsed.success || !spaceId) return;
      setPick(parsed.data);
      setConnection("shown");
      send(spaceId, parsed.data, "look");
    },
    [send, spaceId],
  );

  const onCheck = useCallback(() => {
    if (!shownTool || !spaceId || !ownServer) return;
    const label = joinToolLabel(shownTool);
    send(spaceId, shownTool, "look", (data) => {
      if (data.connected_tool === shownTool) setConnection("connected");
      else
        onReceipt(
          `${label} hasn’t connected yet. Finish signing in from ${label}, then check again.`,
        );
    });
  }, [onReceipt, ownServer, send, shownTool, spaceId]);

  const onTargetChange = useCallback(
    (id: string) => {
      if (id === spaceId) return;
      if (!memberSpaces.some((entry) => entry.id === id)) return;
      setSpaceId(id);
      setConnection((current) => (current === "shown" ? current : "ready"));
      send(id, shownTool, "look");
    },
    [memberSpaces, send, shownTool, spaceId],
  );

  const onConnectStart = useCallback(() => {
    setConnection((current) =>
      current === "ready" || current === "expired" ? "waiting" : current,
    );
    setPick(shownTool);
    if (spaceId && shownTool) send(spaceId, shownTool, "keep");
  }, [send, shownTool, spaceId]);

  const onAdmin = useCallback(() => {
    seq.current += 1;
    setPick(shownTool);
    setConnection("admin");
  }, [shownTool]);

  const onRetry = useCallback(() => {
    if (spaceId) send(spaceId, shownTool, lastUse.current);
  }, [send, shownTool, spaceId]);

  const onServerChange = useCallback((next: string) => {
    setServer(next);
    setConnection("ready");
  }, []);

  const watched =
    flowOpen &&
    shownConnection === "waiting" &&
    ownServer &&
    !failed &&
    spaceId !== undefined
      ? shownTool
      : undefined;
  useConnectWatch(
    watched && spaceId ? `${spaceId}:${watched}` : undefined,
    check,
    async () => {
      if (!watched || !spaceId) return undefined;
      const request = ++seq.current;
      const result = await fetchJoinPrompt(
        webBase,
        namespace.id,
        spaceId,
        watched,
        "look",
      );
      if (request !== seq.current || !result.ok) return undefined;
      return () => {
        if (request !== seq.current) return;
        setAnswer({
          spaceId,
          tool: watched,
          data: result.answer,
        });
        if (result.answer.connected_tool === watched) {
          setConnection("connected");
        }
      };
    },
    () => {
      setConnection("expired");
    },
  );

  function answerFor(code: string): JoinPromptAnswer | undefined {
    if (!currentSpace || !answer) return undefined;
    const matched = answerMatches && answer.tool === code;
    return {
      ...answer.data,
      space: {
        id: currentSpace.id,
        slug: currentSpace.slug,
        name: currentSpace.name,
      },
      prompt: spaceMatches ? answer.data.prompt : "",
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

  const pluginTool =
    answer?.data.connected_tool ?? answer?.data.connected_tools?.[0] ?? null;
  const offeredUnder = (tool: string | null): PluginOffer | undefined => {
    if (!answer || tool !== pluginTool) return undefined;
    if (tool !== "claude-code" && tool !== "codex") return undefined;
    const request = answer.data.plugin_request;
    if (!request || pluginDismissed[tool]) return undefined;
    return {
      request,
      tool,
      onDismiss: () => {
        setPluginDismissed((current) => ({ ...current, [tool]: true }));
      },
    };
  };

  const target =
    currentSpace && answer
      ? {
          id: currentSpace.id,
          name: currentSpace.name,
          prompt: spaceMatches ? answer.data.prompt : "",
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
    connectedTool: connectedTool ? joinToolLabel(connectedTool) : undefined,
    plugin: offeredUnder(connectedTool),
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
      plugin: offeredUnder(shownTool ?? connectedTool),
      connection: shownConnection,
      ownServer,
      error: failed ? joinPromptReadError : undefined,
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
