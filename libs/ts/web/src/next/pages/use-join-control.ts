"use client";

import {
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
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
  const [pendingSwitch, setPendingSwitch] = useState<{
    id: string;
    tool: JoinPromptTool | undefined;
  }>();
  const pendingSpaceId = pendingSwitch?.id;
  const pendingSpaceIdRef = useRef<string | undefined>(undefined);
  const [spaceChosen, setSpaceChosen] = useState(false);
  const [prompts, setPrompts] = useState<Record<string, PromptEntry>>(() =>
    initialPrompts(initialJoin, memberSpaces),
  );
  const [view, setView] = useState(initialView);
  // What the person did to the tool picker; until then the last tool is preset.
  const [choice, setChoice] = useState<{ tool?: string } | undefined>();
  const [lastTool, setLastTool] = useState(initialJoin?.lastTool ?? null);
  const [connection, setConnection] = useState<ToolConnection>("ready");
  // Most recently used live tool from unnamed reads or a completed connection.
  const [recentTool, setRecentTool] = useState<string | null>(
    () => initialJoin?.connectedTool ?? null,
  );
  // Tools known to be live, kept separate from which one was used most recently.
  const [liveTools, setLiveTools] = useState<readonly string[]>(() =>
    initialJoin?.connectedTool ? [initialJoin.connectedTool] : [],
  );
  const connectedTool = recentTool;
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
  const keepChoiceSeq = useRef(0);
  const keepInFlight = useRef(0);
  const [promptVersions, setPromptVersions] = useState<Record<string, number>>(
    {},
  );
  const promptEpochsRef = useRef<Record<string, number>>({});
  const [adoptedSeed, setAdoptedSeed] = useState<InitialJoin | undefined>(
    initialJoin,
  );
  const [adoptedJoin, setAdoptedJoin] = useState<InitialJoin | undefined>(
    initialJoin,
  );
  const fallbackSpaceId = defaultJoinSpace(memberSpaces)?.id;
  useLayoutEffect(() => {
    promptEpochsRef.current = promptVersions;
  }, [promptVersions]);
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
          setPromptVersions((current) => ({
            ...current,
            [initialJoin.spaceId]: (current[initialJoin.spaceId] ?? 0) + 1,
          }));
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
            : fallbackSpaceId,
      );
      setRecentTool(seedConnected);
      setLiveTools(seedConnected ? [seedConnected] : []);
      setLastTool(initialJoin.lastTool);
      if (seedConnected === "claude-code" || seedConnected === "codex") {
        setPluginRequests((current) => ({
          ...current,
          [seedConnected]: initialJoin.pluginRequest,
        }));
      }
    } else if (!spaceChosen) {
      setSpaceId(fallbackSpaceId);
    }
  }

  if (
    pendingSpaceId !== undefined &&
    !memberSpaces.some(({ id }) => id === pendingSpaceId)
  ) {
    setPendingSwitch(undefined);
  }
  useEffect(() => {
    if (pendingSpaceId === undefined) pendingSpaceIdRef.current = undefined;
  }, [pendingSpaceId]);
  if (spaceId !== undefined && !memberSpaces.some(({ id }) => id === spaceId)) {
    const seed =
      initialJoin && memberSpaces.some(({ id }) => id === initialJoin.spaceId)
        ? initialJoin
        : undefined;
    setSpaceId(seed?.spaceId ?? fallbackSpaceId);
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
          setPromptVersions((current) => ({
            ...current,
            [seed.spaceId]: (current[seed.spaceId] ?? 0) + 1,
          }));
          setEntries((current) => withoutSpaceEntries(current, seed.spaceId));
        }
      }
    }
  }

  const switching = pendingSpaceId !== undefined;
  const currentSpace = memberSpaces.find(({ id }) => id === spaceId);
  const selectedSpace =
    (pendingSpaceId
      ? memberSpaces.find(({ id }) => id === pendingSpaceId)
      : undefined) ?? currentSpace;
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
    const entry = switching ? undefined : entryFor(currentSpace.id, code);
    return {
      namespace: { id: namespace.id },
      space: {
        id: selectedSpace?.id ?? currentSpace.id,
        slug: selectedSpace?.slug ?? currentSpace.slug,
        name: selectedSpace?.name ?? currentSpace.name,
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
      {
        markRecent = false,
        adoptLastTool = true,
        preserveTool,
      }: {
        markRecent?: boolean;
        adoptLastTool?: boolean;
        preserveTool?: JoinPromptTool;
      } = {},
    ) => {
      setPrompts((current) => ({
        ...current,
        [spaceKey]: { prompt: answer.prompt, mcpAddress: answer.mcp_address },
      }));
      if (adoptLastTool) setLastTool(answer.last_named_tool);
      if (!tool) {
        const nextLive = answer.connected_tool;
        setRecentTool(nextLive);
        if (nextLive === "claude-code" || nextLive === "codex") {
          setPluginRequests((current) => ({
            ...current,
            [nextLive]: answer.plugin_request,
          }));
        }
        const parsedLast = joinPromptTool.safeParse(
          adoptLastTool ? answer.last_named_tool : null,
        );
        const dropLast =
          nextLive !== null &&
          parsedLast.success &&
          parsedLast.data !== nextLive &&
          parsedLast.data !== preserveTool;
        if (nextLive === null) {
          setLiveTools([]);
        } else {
          setLiveTools((current) => {
            const kept = current.filter(
              (entry) =>
                entry !== nextLive && (!dropLast || entry !== parsedLast.data),
            );
            return [nextLive, ...kept];
          });
          if (dropLast) {
            const suffix = `:${parsedLast.data}`;
            setEntries((current) => {
              if (!Object.keys(current).some((entry) => entry.endsWith(suffix)))
                return current;
              return Object.fromEntries(
                Object.entries(current).filter(
                  ([entry]) => !entry.endsWith(suffix),
                ),
              );
            });
          }
        }
        return;
      }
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
      if (answer.connected_tool === tool) {
        setRecentTool((current) =>
          markRecent || current === null ? tool : current,
        );
      } else {
        setRecentTool((current) => (current === tool ? null : current));
      }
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
      markRecent = false,
    ) => {
      const seq = ++requestSeq.current;
      const epoch = promptEpochsRef.current[space] ?? 0;
      const isKeep = use === "keep";
      const saveSeq = isKeep ? ++keepChoiceSeq.current : keepChoiceSeq.current;
      const hadInFlight = !isKeep && keepInFlight.current > 0;
      if (isKeep) keepInFlight.current += 1;
      const stale = () =>
        seq !== requestSeq.current ||
        epoch !== (promptEpochsRef.current[space] ?? 0);
      void (async () => {
        const result = await fetchJoinPrompt(
          webBase,
          namespace.id,
          space,
          tool,
          use,
        );
        if (isKeep) {
          keepInFlight.current = Math.max(0, keepInFlight.current - 1);
          if (!result.ok) {
            if (!stale()) failed(result);
            return;
          }
          const adoptLastTool = saveSeq === keepChoiceSeq.current;
          if (!stale()) {
            const lostDisplayed =
              tool !== undefined &&
              tool === connectedTool &&
              result.answer.connected_tool === null;
            const fallback = lostDisplayed
              ? await fetchJoinPrompt(
                  webBase,
                  namespace.id,
                  space,
                  undefined,
                  "look",
                )
              : undefined;
            if (!stale()) {
              applyAnswer(space, tool, result.answer, {
                markRecent,
                adoptLastTool,
              });
              if (fallback?.ok) {
                applyAnswer(space, undefined, fallback.answer, {
                  adoptLastTool: false,
                  preserveTool: tool,
                });
              }
              then?.(result.answer);
            } else if (adoptLastTool) {
              setLastTool(result.answer.last_named_tool);
            }
          } else if (adoptLastTool) {
            setLastTool(result.answer.last_named_tool);
          }
          return;
        }
        if (stale()) return;
        if (!result.ok) {
          failed(result);
          return;
        }
        const lostDisplayed =
          tool !== undefined &&
          tool === connectedTool &&
          result.answer.connected_tool === null;
        const fallback = lostDisplayed
          ? await fetchJoinPrompt(
              webBase,
              namespace.id,
              space,
              undefined,
              "look",
            )
          : undefined;
        if (stale()) return;
        const adoptLastTool =
          !hadInFlight &&
          keepInFlight.current === 0 &&
          saveSeq === keepChoiceSeq.current;
        applyAnswer(space, tool, result.answer, {
          markRecent,
          adoptLastTool: fallback?.ok ? false : adoptLastTool,
        });
        if (fallback?.ok) {
          applyAnswer(space, undefined, fallback.answer, {
            adoptLastTool,
            preserveTool: tool,
          });
        }
        then?.(result.answer);
      })();
    },
    [applyAnswer, connectedTool, failed, namespace.id, webBase],
  );

  const pendingPrompt = pendingSpaceId ? prompts[pendingSpaceId] : undefined;
  const pendingVersion = pendingSpaceId
    ? (promptVersions[pendingSpaceId] ?? 0)
    : 0;
  useEffect(() => {
    if (!pendingSwitch) return;
    let current = true;
    const epoch = promptEpochsRef.current[pendingSwitch.id] ?? 0;
    const readKeepSeq = keepChoiceSeq.current;
    const hadInFlight = keepInFlight.current > 0;
    const stale = () =>
      !current || epoch !== (promptEpochsRef.current[pendingSwitch.id] ?? 0);
    const load = async () => {
      const result = await fetchJoinPrompt(
        webBase,
        namespace.id,
        pendingSwitch.id,
        pendingSwitch.tool,
        "look",
      );
      if (stale()) return;
      if (!result.ok) {
        pendingSpaceIdRef.current = undefined;
        setPendingSwitch(undefined);
        failed(result);
        return;
      }
      const lostDisplayed =
        pendingSwitch.tool !== undefined &&
        pendingSwitch.tool === connectedTool &&
        result.answer.connected_tool === null;
      const fallback = lostDisplayed
        ? await fetchJoinPrompt(
            webBase,
            namespace.id,
            pendingSwitch.id,
            undefined,
            "look",
          )
        : undefined;
      if (stale()) return;
      if (fallback && !fallback.ok) {
        pendingSpaceIdRef.current = undefined;
        setPendingSwitch(undefined);
        failed(fallback);
        return;
      }
      const adoptLastTool =
        !hadInFlight &&
        keepInFlight.current === 0 &&
        readKeepSeq === keepChoiceSeq.current;
      applyAnswer(pendingSwitch.id, pendingSwitch.tool, result.answer, {
        adoptLastTool: fallback ? false : adoptLastTool,
      });
      if (fallback?.ok) {
        applyAnswer(pendingSwitch.id, undefined, fallback.answer, {
          adoptLastTool,
          preserveTool: pendingSwitch.tool,
        });
      }
      setSpaceId(pendingSwitch.id);
      setSpaceChosen(true);
      pendingSpaceIdRef.current = undefined;
      setPendingSwitch(undefined);
    };
    void load();
    return () => {
      current = false;
    };
  }, [
    applyAnswer,
    connectedTool,
    failed,
    namespace.id,
    pendingPrompt?.mcpAddress,
    pendingPrompt?.prompt,
    pendingSwitch,
    pendingVersion,
    webBase,
  ]);

  const staleTool =
    flowOpen &&
    !switching &&
    ownServer &&
    reloadRequest &&
    reloadRequest.spaceId === spaceId &&
    reloadRequest.tool === choice?.tool &&
    reloadRequest.prompt === currentPrompt?.prompt &&
    reloadRequest.mcpAddress === currentPrompt.mcpAddress &&
    !entryFor(reloadRequest.spaceId, reloadRequest.tool)
      ? reloadRequest.tool
      : undefined;
  const isReload = staleTool !== undefined;
  const unread =
    staleTool ??
    (flowOpen && !switching && !choice && ownServer && !presetEntry
      ? preset
      : undefined);
  const currentVersion = spaceId ? (promptVersions[spaceId] ?? 0) : 0;
  useEffect(() => {
    if (!unread || !spaceId) return;
    let current = true;
    const epoch = promptEpochsRef.current[spaceId] ?? 0;
    const readKeepSeq = keepChoiceSeq.current;
    const hadInFlight = keepInFlight.current > 0;
    const load = async () => {
      const result = await fetchJoinPrompt(
        webBase,
        namespace.id,
        spaceId,
        unread,
        "look",
      );
      if (!current || epoch !== (promptEpochsRef.current[spaceId] ?? 0)) return;
      if (result.ok) {
        applyAnswer(spaceId, unread, result.answer, {
          adoptLastTool:
            !hadInFlight &&
            keepInFlight.current === 0 &&
            readKeepSeq === keepChoiceSeq.current,
        });
        if (isReload) setReloadRequest(undefined);
        return;
      }
      if (isReload) {
        setReloadRequest(undefined);
        setChoice(undefined);
        failed(result);
      }
    };
    void load();
    return () => {
      current = false;
    };
  }, [
    applyAnswer,
    currentPrompt?.mcpAddress,
    currentPrompt?.prompt,
    currentVersion,
    failed,
    isReload,
    namespace.id,
    spaceId,
    unread,
    webBase,
  ]);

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
      if (id !== undefined && pendingSpaceIdRef.current !== undefined) return;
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
      if (pendingSpaceIdRef.current !== undefined) return;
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
    if (pendingSpaceIdRef.current !== undefined) return;
    if (!toolId || !currentSpace || !ownServer) return;
    const parsed = joinPromptTool.safeParse(toolId);
    if (!parsed.success) return;
    const label = joinToolLabel(parsed.data);
    read(
      currentSpace.id,
      parsed.data,
      "look",
      (answer) => {
        if (answer.connected_tool === parsed.data) setConnection("connected");
        else
          onReceipt(
            `${label} hasn’t connected yet. Finish signing in from ${label}, then check again.`,
          );
      },
      true,
    );
  }, [currentSpace, onReceipt, ownServer, read, toolId]);

  const onTargetChange = useCallback(
    (id: string) => {
      if (id === (pendingSpaceIdRef.current ?? spaceId)) return;
      const space = memberSpaces.find((entry) => entry.id === id);
      if (!space) return;
      const parsed = toolId ? joinPromptTool.safeParse(toolId) : undefined;
      requestSeq.current += 1;
      pendingSpaceIdRef.current = space.id;
      setPendingSwitch({ id: space.id, tool: parsed?.data });
      setReloadRequest(undefined);
      setConnection((current) => (current === "shown" ? current : "ready"));
    },
    [memberSpaces, spaceId, toolId],
  );

  const onServerChange = useCallback((next: string) => {
    setServer(next);
    setConnection("ready");
  }, []);

  const onConnectStart = useCallback(() => {
    if (pendingSpaceIdRef.current !== undefined) return;
    setConnection((current) =>
      current === "ready" || current === "expired" ? "waiting" : current,
    );
    // The preset goes once its tool connects, and the steps must stay.
    setChoice(toolId === undefined ? undefined : { tool: toolId });
    const parsed = joinPromptTool.safeParse(toolId);
    // A copy keeps the tool too; a failed save changes nothing on the page.
    if (parsed.success && currentSpace) {
      const seq = ++keepChoiceSeq.current;
      keepInFlight.current += 1;
      void fetchJoinPrompt(
        webBase,
        namespace.id,
        currentSpace.id,
        parsed.data,
        "keep",
      )
        .then((result) => {
          if (seq !== keepChoiceSeq.current || !result.ok) return;
          setLastTool(result.answer.last_named_tool);
        })
        .finally(() => {
          keepInFlight.current = Math.max(0, keepInFlight.current - 1);
        });
    }
  }, [currentSpace, namespace.id, toolId, webBase]);

  const onAdmin = useCallback(() => {
    requestSeq.current += 1;
    setChoice({ tool: toolId });
    setConnection("admin");
  }, [toolId]);

  const watched =
    flowOpen &&
    !switching &&
    shownConnection === "waiting" &&
    ownServer &&
    spaceId
      ? joinPromptTool.safeParse(toolId).data
      : undefined;
  const watchKey =
    watched && spaceId
      ? `${spaceId}:${watched}:${currentPrompt?.prompt ?? ""}:${currentPrompt?.mcpAddress ?? ""}`
      : undefined;
  useConnectWatch(
    watchKey,
    check,
    async () => {
      if (!watched || !spaceId) return undefined;
      const epoch = promptEpochsRef.current[spaceId] ?? 0;
      const readKeepSeq = keepChoiceSeq.current;
      const hadInFlight = keepInFlight.current > 0;
      const result = await fetchJoinPrompt(
        webBase,
        namespace.id,
        spaceId,
        watched,
        "look",
      );
      if (!result.ok || epoch !== (promptEpochsRef.current[spaceId] ?? 0))
        return undefined;
      return () => {
        if (epoch !== (promptEpochsRef.current[spaceId] ?? 0)) return;
        applyAnswer(spaceId, watched, result.answer, {
          markRecent: true,
          adoptLastTool:
            !hadInFlight &&
            keepInFlight.current === 0 &&
            readKeepSeq === keepChoiceSeq.current,
        });
        if (result.answer.connected_tool === watched)
          setConnection("connected");
      };
    },
    () => {
      setConnection("expired");
    },
  );

  const target =
    selectedSpace && currentPrompt
      ? {
          id: selectedSpace.id,
          name: selectedSpace.name,
          prompt: switching ? "" : currentPrompt.prompt,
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
            switching,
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
