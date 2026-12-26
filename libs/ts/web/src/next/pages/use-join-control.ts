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
import type { AgentMemberSpace } from "./agents-data";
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
  lastTool: string | null;
  pluginRequest: string | null;
};

export type ConnectCheck = {
  checkIntervalSeconds: number;
  checkDurationSeconds: number;
};

type PromptEntry = { prompt: string; mcpAddress: string };
type ToolEntry = {
  message: string | null;
  step: string | null;
  prompt: string;
  mcpAddress: string;
};

function withoutSpaceEntries(
  entries: Record<string, ToolEntry>,
  spaceKey: string,
): Record<string, ToolEntry> {
  const prefix = `${spaceKey}:`;
  if (!Object.keys(entries).some((key) => key.startsWith(prefix))) {
    return entries;
  }
  return Object.fromEntries(
    Object.entries(entries).filter(([key]) => !key.startsWith(prefix)),
  );
}

/** A pick or a copy keeps the tool as the person's last; any other read keeps nothing. */
type ToolUse = "keep" | "look";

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

function initialPrompts(
  join: InitialJoin | undefined,
  spaces: readonly AgentMemberSpace[],
): Record<string, PromptEntry> {
  if (!join || !spaces.some(({ id }) => id === join.spaceId)) return {};
  return {
    [join.spaceId]: { prompt: join.prompt, mcpAddress: join.mcpAddress },
  };
}

function initialServer(mcpAddress: string | undefined): string {
  if (!mcpAddress) return "";
  const parsed = URL.parse(mcpAddress);
  return parsed?.host ?? "";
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
  const [spaceId, setSpaceId] = useState<string | undefined>(
    () => initialJoin?.spaceId,
  );
  const [spaceChosen, setSpaceChosen] = useState(false);
  const [prompts, setPrompts] = useState<Record<string, PromptEntry>>(() =>
    initialPrompts(initialJoin, memberSpaces),
  );
  const [view, setView] = useState(initialView);
  // What the person did to the tool picker; until then the last tool is preset.
  const [choice, setChoice] = useState<{ tool?: string } | undefined>();
  const [lastTool, setLastTool] = useState(initialJoin?.lastTool ?? null);
  const [connection, setConnection] = useState<ToolConnection>("ready");
  // Most recently seen first.
  const [liveTools, setLiveTools] = useState<readonly string[]>(() =>
    initialJoin?.connectedTool ? [initialJoin.connectedTool] : [],
  );
  const connectedTool = liveTools[0] ?? null;
  const [pluginRequests, setPluginRequests] = useState<
    Partial<Record<PluginTool, string | null>>
  >(() =>
    initialJoin?.connectedTool === "claude-code" ||
    initialJoin?.connectedTool === "codex"
      ? { [initialJoin.connectedTool]: initialJoin.pluginRequest }
      : {},
  );
  const [pluginDismissed, setPluginDismissed] = useState<
    Partial<Record<PluginTool, boolean>>
  >({});
  const [server, setServer] = useState(() =>
    initialServer(initialJoin?.mcpAddress),
  );
  const [entries, setEntries] = useState<Record<string, ToolEntry>>({});
  const [reloadRequest, setReloadRequest] = useState<{
    spaceId: string;
    tool: JoinPromptTool;
    prompt: string;
    mcpAddress: string;
  }>();
  const requestSeq = useRef(0);
  const [adoptedSeed, setAdoptedSeed] = useState<InitialJoin | undefined>(
    initialJoin,
  );
  const [adoptedJoin, setAdoptedJoin] = useState<InitialJoin | undefined>(
    initialJoin,
  );
  useEffect(() => {
    requestSeq.current += 1;
  }, [initialJoin]);
  if (initialJoin !== adoptedSeed) {
    setAdoptedSeed(initialJoin);
    if (
      initialJoin &&
      memberSpaces.some(({ id }) => id === initialJoin.spaceId)
    ) {
      const existing = prompts[initialJoin.spaceId];
      if (
        !existing ||
        existing.prompt !== initialJoin.prompt ||
        existing.mcpAddress !== initialJoin.mcpAddress
      ) {
        setPrompts((current) => ({
          ...current,
          [initialJoin.spaceId]: {
            prompt: initialJoin.prompt,
            mcpAddress: initialJoin.mcpAddress,
          },
        }));
        if (existing) {
          setEntries((current) =>
            withoutSpaceEntries(current, initialJoin.spaceId),
          );
          if (flowOpen && spaceId === initialJoin.spaceId && choice?.tool) {
            const parsed = joinPromptTool.safeParse(choice.tool);
            if (parsed.success) {
              setReloadRequest({
                spaceId: initialJoin.spaceId,
                tool: parsed.data,
                prompt: initialJoin.prompt,
                mcpAddress: initialJoin.mcpAddress,
              });
            }
          }
        }
      }
    }
  }
  if (!flowOpen && initialJoin !== adoptedJoin) {
    setAdoptedJoin(initialJoin);
    if (initialJoin) {
      const { spaceId: seedSpaceId, connectedTool: seedConnected } =
        initialJoin;
      const seedValid = memberSpaces.some(({ id }) => id === seedSpaceId);
      setSpaceId((current) =>
        spaceChosen && current && memberSpaces.some(({ id }) => id === current)
          ? current
          : seedValid
            ? seedSpaceId
            : memberSpaces[0]?.id,
      );
      if (!seedValid && !spaceChosen) setSpaceChosen(false);
      setLiveTools(seedConnected ? [seedConnected] : []);
      setLastTool(initialJoin.lastTool);
      if (seedConnected === "claude-code" || seedConnected === "codex") {
        setPluginRequests((current) => ({
          ...current,
          [seedConnected]: initialJoin.pluginRequest,
        }));
      }
    } else if (!spaceChosen) {
      setSpaceId(memberSpaces[0]?.id);
    }
  }

  if (spaceId !== undefined && !memberSpaces.some(({ id }) => id === spaceId)) {
    const seed =
      initialJoin && memberSpaces.some(({ id }) => id === initialJoin.spaceId)
        ? initialJoin
        : undefined;
    setSpaceId(seed?.spaceId ?? memberSpaces[0]?.id);
    setSpaceChosen(false);
    if (seed) {
      const existing = prompts[seed.spaceId];
      if (
        !existing ||
        existing.prompt !== seed.prompt ||
        existing.mcpAddress !== seed.mcpAddress
      ) {
        setPrompts((current) => ({
          ...current,
          [seed.spaceId]: {
            prompt: seed.prompt,
            mcpAddress: seed.mcpAddress,
          },
        }));
        if (existing) {
          setEntries((current) => withoutSpaceEntries(current, seed.spaceId));
        }
      }
    }
  }

  const currentSpace = memberSpaces.find(({ id }) => id === spaceId);
  const currentPrompt = spaceId ? prompts[spaceId] : undefined;
  const entryFor = (targetSpaceId: string, code: string) => {
    const raw = entries[`${targetSpaceId}:${code}`];
    const prompt = prompts[targetSpaceId];
    return raw &&
      prompt &&
      raw.prompt === prompt.prompt &&
      raw.mcpAddress === prompt.mcpAddress
      ? raw
      : undefined;
  };
  const ownServer =
    !currentPrompt || namesThisServer(currentPrompt.mcpAddress, server);
  // A tool that is connected already needs no steps, so it isn't preset.
  const preset = joinToolCatalog.find(
    ({ code }) =>
      code === lastTool &&
      !liveTools.includes(code) &&
      (view === "connect" || connectedTool === null),
  )?.code;
  const presetEntry = preset && spaceId ? entryFor(spaceId, preset) : undefined;
  const toolId = choice ? choice.tool : presetEntry ? preset : undefined;
  // A tool live here is connected to this server only.
  const connectedHere =
    ownServer && toolId !== undefined && liveTools.includes(toolId);
  const shownConnection: ToolConnection =
    connectedHere && connection !== "connected" && connection !== "shown"
      ? "linked"
      : connection;

  function answerFor(code: string): JoinPromptAnswer | undefined {
    if (!currentSpace || !currentPrompt) return undefined;
    const entry = entryFor(currentSpace.id, code);
    return {
      namespace: { id: namespace.id },
      space: {
        id: currentSpace.id,
        slug: currentSpace.slug,
        name: currentSpace.name,
      },
      join_code: "",
      mcp_address: currentPrompt.mcpAddress,
      prompt: currentPrompt.prompt,
      connect_message: entry?.message ?? null,
      connect_step: entry?.step ?? null,
      connected_tool: connectedTool,
      last_named_tool: lastTool,
      plugin_request:
        code === "claude-code" || code === "codex"
          ? (pluginRequests[code] ?? null)
          : null,
    };
  }

  const toolOptions = { namespaceSlug: namespace.slug, webBase };
  const tools = joinToolCatalog.flatMap(({ code }) => {
    const answer = answerFor(code);
    return answer ? [joinTool(code, answer, toolOptions)] : [];
  });
  const parsedTool = toolId ? joinPromptTool.safeParse(toolId) : undefined;
  const activeTool =
    parsedTool?.success === true
      ? (() => {
          const answer = answerFor(parsedTool.data);
          return answer
            ? joinTool(parsedTool.data, answer, toolOptions)
            : undefined;
        })()
      : undefined;

  const failed = useCallback(
    (result: FetchResult) => {
      if (!result.ok) {
        if (result.reload) window.location.reload();
        else onReceipt(joinPromptReadError);
      }
    },
    [onReceipt],
  );

  const applyAnswer = useCallback(
    (
      spaceKey: string,
      tool: JoinPromptTool | undefined,
      answer: JoinPromptAnswer,
    ) => {
      setPrompts((current) => ({
        ...current,
        [spaceKey]: { prompt: answer.prompt, mcpAddress: answer.mcp_address },
      }));
      setLastTool(answer.last_named_tool);
      if (!tool) return;
      setEntries((current) => ({
        ...current,
        [`${spaceKey}:${tool}`]: {
          message: answer.connect_message,
          step: answer.connect_step,
          prompt: answer.prompt,
          mcpAddress: answer.mcp_address,
        },
      }));
      setLiveTools((current) => {
        const others = current.filter((entry) => entry !== tool);
        return answer.connected_tool === tool ? [tool, ...others] : others;
      });
      // Another tool's answer says nothing about this tool's plugin.
      if (tool === "claude-code" || tool === "codex") {
        setPluginRequests((current) => ({
          ...current,
          [tool]: answer.plugin_request,
        }));
      }
    },
    [],
  );

  const read = useCallback(
    (
      space: string,
      tool: JoinPromptTool | undefined,
      use: ToolUse,
      then?: (answer: JoinPromptAnswer) => void,
    ) => {
      const seq = ++requestSeq.current;
      void (async () => {
        const result = await fetchJoinPrompt(
          webBase,
          namespace.id,
          space,
          tool,
          use,
        );
        if (seq !== requestSeq.current) return;
        if (!result.ok) {
          failed(result);
          return;
        }
        applyAnswer(space, tool, result.answer);
        then?.(result.answer);
      })();
    },
    [applyAnswer, failed, namespace.id, webBase],
  );

  const staleTool =
    flowOpen &&
    ownServer &&
    reloadRequest &&
    reloadRequest.spaceId === spaceId &&
    reloadRequest.tool === choice?.tool &&
    reloadRequest.prompt === currentPrompt?.prompt &&
    reloadRequest.mcpAddress === currentPrompt.mcpAddress &&
    !entryFor(reloadRequest.spaceId, reloadRequest.tool)
      ? reloadRequest.tool
      : undefined;
  const unread =
    staleTool ??
    (flowOpen && !choice && ownServer && !presetEntry ? preset : undefined);
  // Its own read, so that a failed one leaves the picker unset and says nothing.
  useEffect(() => {
    if (!unread || !spaceId) return;
    let current = true;
    const load = async () => {
      const result = await fetchJoinPrompt(
        webBase,
        namespace.id,
        spaceId,
        unread,
        "look",
      );
      if (current && result.ok) applyAnswer(spaceId, unread, result.answer);
    };
    void load();
    return () => {
      current = false;
    };
  }, [applyAnswer, namespace.id, spaceId, unread, webBase]);

  const open = useCallback(
    (nextView: "prompt" | "connect") => {
      requestSeq.current += 1;
      setView(nextView);
      setServer(initialServer(currentPrompt?.mcpAddress));
      setChoice(undefined);
      setReloadRequest(undefined);
      setConnection("ready");
    },
    [currentPrompt],
  );

  const onToolChange = useCallback(
    (id?: string) => {
      requestSeq.current += 1;
      setChoice(id === undefined ? undefined : { tool: id });
      setReloadRequest(undefined);
      setConnection("ready");
      const parsed = joinPromptTool.safeParse(id);
      if (parsed.success && currentSpace)
        read(currentSpace.id, parsed.data, "keep");
    },
    [currentSpace, read],
  );

  const onShowMessage = useCallback(
    (id: string) => {
      const parsed = joinPromptTool.safeParse(id);
      if (!parsed.success || !currentSpace) return;
      setChoice({ tool: id });
      setReloadRequest(undefined);
      setConnection("shown");
      read(currentSpace.id, parsed.data, "look");
    },
    [currentSpace, read],
  );

  const onCheck = useCallback(() => {
    if (!toolId || !currentSpace || !ownServer) return;
    const parsed = joinPromptTool.safeParse(toolId);
    if (!parsed.success) return;
    const label = joinToolLabel(parsed.data);
    read(currentSpace.id, parsed.data, "look", (answer) => {
      if (answer.connected_tool === parsed.data) setConnection("connected");
      else
        onReceipt(
          `${label} hasn’t connected yet. Finish signing in from ${label}, then check again.`,
        );
    });
  }, [currentSpace, onReceipt, ownServer, read, toolId]);

  const onTargetChange = useCallback(
    (id: string) => {
      if (id === spaceId) return;
      const space = memberSpaces.find((entry) => entry.id === id);
      if (!space) return;
      const parsed = joinPromptTool.safeParse(toolId ?? connectedTool);
      setConnection((current) => (current === "shown" ? current : "ready"));
      read(space.id, parsed.data, "look", () => {
        setSpaceId(space.id);
        setSpaceChosen(true);
      });
    },
    [connectedTool, memberSpaces, read, spaceId, toolId],
  );

  const onServerChange = useCallback((next: string) => {
    setServer(next);
    setConnection("ready");
  }, []);

  const onConnectStart = useCallback(() => {
    setConnection((current) =>
      current === "ready" || current === "expired" ? "waiting" : current,
    );
    // The preset goes once its tool connects, and the steps must stay.
    setChoice(toolId === undefined ? undefined : { tool: toolId });
    const parsed = joinPromptTool.safeParse(toolId);
    // A copy keeps the tool too; a failed save changes nothing on the page.
    if (parsed.success && currentSpace) {
      const seq = ++requestSeq.current;
      void fetchJoinPrompt(
        webBase,
        namespace.id,
        currentSpace.id,
        parsed.data,
        "keep",
      ).then((result) => {
        if (seq !== requestSeq.current || !result.ok) return;
        setLastTool(result.answer.last_named_tool);
      });
    }
  }, [currentSpace, namespace.id, toolId, webBase]);

  const onAdmin = useCallback(() => {
    requestSeq.current += 1;
    setChoice({ tool: toolId });
    setConnection("admin");
  }, [toolId]);

  const watched =
    flowOpen && shownConnection === "waiting" && ownServer && spaceId
      ? joinPromptTool.safeParse(toolId).data
      : undefined;
  useConnectWatch(
    watched && spaceId ? `${spaceId}:${watched}` : undefined,
    check,
    async () => {
      if (!watched || !spaceId) return undefined;
      const result = await fetchJoinPrompt(
        webBase,
        namespace.id,
        spaceId,
        watched,
        "look",
      );
      if (!result.ok) return undefined;
      return () => {
        applyAnswer(spaceId, watched, result.answer);
        if (result.answer.connected_tool === watched)
          setConnection("connected");
      };
    },
    () => {
      setConnection("expired");
    },
  );

  const target =
    currentSpace && currentPrompt
      ? {
          id: currentSpace.id,
          name: currentSpace.name,
          prompt: currentPrompt.prompt,
        }
      : undefined;
  const targets = memberSpaces.map((space) => ({
    id: space.id,
    name: space.name,
    prompt: prompts[space.id]?.prompt ?? "",
  }));

  const offeredUnder = (tool: string | null): PluginOffer | undefined => {
    if (tool !== "claude-code" && tool !== "codex") return undefined;
    const request = pluginRequests[tool];
    if (!request || pluginDismissed[tool]) return undefined;
    return {
      request,
      tool,
      onDismiss: () => {
        setPluginDismissed((current) => ({ ...current, [tool]: true }));
      },
    };
  };

  const joinValue =
    target && currentSpace && currentPrompt
      ? {
          targets,
          target,
          connected: connectedTool !== null,
          connectedTool: connectedTool
            ? joinToolLabel(connectedTool)
            : undefined,
          plugin: offeredUnder(connectedTool),
          onTargetChange,
          onConnect: () => {
            open("connect");
          },
        }
      : undefined;

  return {
    join: joinValue,
    joinFlow:
      target && currentSpace && currentPrompt
        ? {
            view,
            tools,
            tool: activeTool,
            plugin: offeredUnder(toolId ?? connectedTool),
            connection: shownConnection,
            ownServer,
            onToolChange,
            onShowMessage,
            onConnectStart,
            onAdmin,
            onCheck,
            onViewChange: setView,
            server,
            onServerChange,
          }
        : undefined,
    open,
  };
}
