"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { useCallback, useEffect, useRef, useState } from "react";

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
  pluginRequest: string | null;
};

export type ConnectCheck = {
  checkIntervalSeconds: number;
  checkDurationSeconds: number;
};

type PromptEntry = { prompt: string; mcpAddress: string };
type ToolEntry = { message: string | null; step: string | null };

type FetchResult =
  | { readonly ok: true; readonly answer: JoinPromptAnswer }
  | { readonly ok: false; readonly reload?: boolean };

function joinPromptEndpoint(
  webBase: string,
  namespaceId: string,
  spaceId: string,
  tool: JoinPromptTool,
): string {
  const url = new URL(webBase.replace(/\/+$/u, "") + "/web/join-prompt");
  url.searchParams.set("namespace", namespaceId);
  // A slug can be renamed and then taken by another space; the ID stays this one.
  url.searchParams.set("space", spaceId);
  url.searchParams.set("tool", tool);
  // The way by hand and the skill link stay on the page after the tool connects.
  url.searchParams.set("connect_step", "true");
  return url.toString();
}

async function fetchJoinPrompt(
  webBase: string,
  namespaceId: string,
  spaceId: string,
  tool: JoinPromptTool,
): Promise<FetchResult> {
  try {
    const response = await fetch(
      joinPromptEndpoint(webBase, namespaceId, spaceId, tool),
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

export function useJoinControl({
  namespace,
  memberSpaces,
  initialJoin,
  initialView = "prompt",
  webBase,
  flowOpen,
  check,
  onReceipt,
  onLiveReceipt,
}: {
  namespace: { id: string; slug: string; name: string };
  memberSpaces: readonly AgentMemberSpace[];
  initialJoin?: InitialJoin;
  initialView?: "prompt" | "connect";
  webBase: string;
  flowOpen: boolean;
  check: ConnectCheck;
  onReceipt: (message: string) => void;
  onLiveReceipt?: (message: (t: Translate) => string) => void;
}) {
  const t = useTranslations();
  const [spaceId, setSpaceId] = useState<string | undefined>(
    () => initialJoin?.spaceId,
  );
  const [prompts, setPrompts] = useState<Record<string, PromptEntry>>(() =>
    initialPrompts(initialJoin, memberSpaces),
  );
  const [view, setView] = useState(initialView);
  const [toolId, setToolId] = useState<string | undefined>();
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
      setPrompts((current) => {
        const existing = current[initialJoin.spaceId];
        if (
          existing &&
          existing.prompt === initialJoin.prompt &&
          existing.mcpAddress === initialJoin.mcpAddress
        )
          return current;
        return {
          ...current,
          [initialJoin.spaceId]: {
            prompt: initialJoin.prompt,
            mcpAddress: initialJoin.mcpAddress,
          },
        };
      });
    }
  }
  if (!flowOpen && initialJoin !== adoptedJoin) {
    setAdoptedJoin(initialJoin);
    if (initialJoin) {
      const { spaceId: seedSpaceId, connectedTool: seedConnected } =
        initialJoin;
      setSpaceId((current) =>
        current && memberSpaces.some(({ id }) => id === current)
          ? current
          : seedSpaceId,
      );
      setLiveTools(seedConnected ? [seedConnected] : []);
      if (seedConnected === "claude-code" || seedConnected === "codex") {
        setPluginRequests((current) => ({
          ...current,
          [seedConnected]: initialJoin.pluginRequest,
        }));
      }
    }
  }

  if (spaceId !== undefined && !memberSpaces.some(({ id }) => id === spaceId)) {
    const seed =
      initialJoin && memberSpaces.some(({ id }) => id === initialJoin.spaceId)
        ? initialJoin
        : undefined;
    setSpaceId(seed?.spaceId ?? memberSpaces[0]?.id);
    if (seed) {
      setPrompts((current) => {
        const existing = current[seed.spaceId];
        if (
          existing &&
          existing.prompt === seed.prompt &&
          existing.mcpAddress === seed.mcpAddress
        )
          return current;
        return {
          ...current,
          [seed.spaceId]: {
            prompt: seed.prompt,
            mcpAddress: seed.mcpAddress,
          },
        };
      });
    }
  }

  const currentSpace = memberSpaces.find(({ id }) => id === spaceId);
  const currentPrompt = spaceId ? prompts[spaceId] : undefined;
  const ownServer =
    !currentPrompt || namesThisServer(currentPrompt.mcpAddress, server);
  // A tool live here is connected to this server only.
  const connectedHere =
    ownServer && toolId !== undefined && liveTools.includes(toolId);
  const shownConnection: ToolConnection =
    connectedHere && connection !== "connected" && connection !== "shown"
      ? "linked"
      : connection;

  function answerFor(code: string): JoinPromptAnswer | undefined {
    if (!currentSpace || !currentPrompt) return undefined;
    const entry = entries[`${currentSpace.id}:${code}`];
    return {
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
      plugin_request:
        code === "claude-code" || code === "codex"
          ? (pluginRequests[code] ?? null)
          : null,
    };
  }

  const toolOptions = { namespaceSlug: namespace.slug, webBase };
  const tools = joinToolCatalog.flatMap(({ code }) => {
    const answer = answerFor(code);
    return answer ? [joinTool(code, answer, toolOptions, t)] : [];
  });
  const parsedTool = toolId ? joinPromptTool.safeParse(toolId) : undefined;
  const activeTool =
    parsedTool?.success === true
      ? (() => {
          const answer = answerFor(parsedTool.data);
          return answer
            ? joinTool(parsedTool.data, answer, toolOptions, t)
            : undefined;
        })()
      : undefined;

  const failed = useCallback(
    (result: FetchResult) => {
      if (!result.ok) {
        if (result.reload) window.location.reload();
        else if (onLiveReceipt)
          onLiveReceipt((currentT) =>
            currentT("web.agents.joinControl.readError", {
              brand: currentT("brand"),
            }),
          );
        else
          onReceipt(
            t("web.agents.joinControl.readError", { brand: t("brand") }),
          );
      }
    },
    [onLiveReceipt, onReceipt, t],
  );

  const applyAnswer = useCallback(
    (spaceKey: string, tool: JoinPromptTool, answer: JoinPromptAnswer) => {
      setPrompts((current) => ({
        ...current,
        [spaceKey]: { prompt: answer.prompt, mcpAddress: answer.mcp_address },
      }));
      setEntries((current) => ({
        ...current,
        [`${spaceKey}:${tool}`]: {
          message: answer.connect_message,
          step: answer.connect_step,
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
      tool: JoinPromptTool,
      then?: (answer: JoinPromptAnswer) => void,
    ) => {
      const seq = ++requestSeq.current;
      void (async () => {
        const result = await fetchJoinPrompt(
          webBase,
          namespace.id,
          space,
          tool,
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

  const open = useCallback(
    (nextView: "prompt" | "connect") => {
      requestSeq.current += 1;
      setView(nextView);
      setServer(initialServer(currentPrompt?.mcpAddress));
      setToolId(undefined);
      setConnection("ready");
    },
    [currentPrompt],
  );

  const onToolChange = useCallback(
    (id?: string) => {
      requestSeq.current += 1;
      setToolId(id);
      setConnection("ready");
      const parsed = joinPromptTool.safeParse(id);
      if (parsed.success && currentSpace) read(currentSpace.id, parsed.data);
    },
    [currentSpace, read],
  );

  const onShowMessage = useCallback(
    (id: string) => {
      const parsed = joinPromptTool.safeParse(id);
      if (!parsed.success || !currentSpace) return;
      setToolId(id);
      setConnection("shown");
      read(currentSpace.id, parsed.data);
    },
    [currentSpace, read],
  );

  const onCheck = useCallback(() => {
    if (!toolId || !currentSpace || !ownServer) return;
    const parsed = joinPromptTool.safeParse(toolId);
    if (!parsed.success) return;
    const label = joinToolLabel(parsed.data, t);
    read(currentSpace.id, parsed.data, (answer) => {
      if (answer.connected_tool === parsed.data) setConnection("connected");
      else if (onLiveReceipt)
        onLiveReceipt((currentT) =>
          currentT("web.agents.joinControl.notConnected", {
            tool: joinToolLabel(parsed.data, currentT),
          }),
        );
      else onReceipt(t("web.agents.joinControl.notConnected", { tool: label }));
    });
  }, [currentSpace, onLiveReceipt, onReceipt, ownServer, read, t, toolId]);

  const onTargetChange = useCallback(
    (id: string) => {
      if (id === spaceId) return;
      const space = memberSpaces.find((entry) => entry.id === id);
      if (!space) return;
      const requested = toolId ?? connectedTool ?? "other";
      const parsed = joinPromptTool.safeParse(requested);
      if (!parsed.success) return;
      setConnection((current) => (current === "shown" ? current : "ready"));
      read(space.id, parsed.data, () => {
        setSpaceId(space.id);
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
  }, []);

  const onAdmin = useCallback(() => {
    requestSeq.current += 1;
    setConnection("admin");
  }, []);

  const watched =
    flowOpen && shownConnection === "waiting" && ownServer && spaceId
      ? joinPromptTool.safeParse(toolId).data
      : undefined;
  const { checkIntervalSeconds, checkDurationSeconds } = check;
  // Its own read, so that a failed one says nothing.
  useEffect(() => {
    if (!watched || !spaceId) return;
    let current = true;
    let reading = false;
    const look = async () => {
      if (reading || document.visibilityState !== "visible") return;
      reading = true;
      const result = await fetchJoinPrompt(
        webBase,
        namespace.id,
        spaceId,
        watched,
      );
      reading = false;
      if (!current || !result.ok) return;
      applyAnswer(spaceId, watched, result.answer);
      if (result.answer.connected_tool === watched) setConnection("connected");
    };
    const wake = () => void look();
    const interval = window.setInterval(wake, checkIntervalSeconds * 1000);
    const deadline = window.setTimeout(() => {
      setConnection("expired");
    }, checkDurationSeconds * 1000);
    window.addEventListener("focus", wake);
    document.addEventListener("visibilitychange", wake);
    return () => {
      current = false;
      window.clearInterval(interval);
      window.clearTimeout(deadline);
      window.removeEventListener("focus", wake);
      document.removeEventListener("visibilitychange", wake);
    };
  }, [
    applyAnswer,
    checkDurationSeconds,
    checkIntervalSeconds,
    namespace.id,
    spaceId,
    watched,
    webBase,
  ]);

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
          connectedToolCode: connectedTool ?? undefined,
          connectedTool: connectedTool
            ? joinToolLabel(connectedTool, t)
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
            connectedToolCode: connectedTool ?? undefined,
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
