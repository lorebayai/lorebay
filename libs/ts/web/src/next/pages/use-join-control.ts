"use client";

import { useCallback, useEffect, useRef, useState } from "react";

import {
  joinPromptAnswer,
  joinPromptTool,
  type JoinPromptAnswer,
  type JoinPromptTool,
} from "../../api/space-settings";
import type { ToolConnection } from "../../views/agents/join-prompt/join-view";
import type { AgentMemberSpace } from "./agents-data";
import { joinTool, joinToolCatalog, joinToolLabel } from "./join-tools";

export type InitialJoin = {
  spaceId: string;
  prompt: string;
  mcpAddress: string;
  connectedTool: string | null;
};

type PromptEntry = { prompt: string; mcpAddress: string };

type FetchResult =
  | { readonly ok: true; readonly answer: JoinPromptAnswer }
  | { readonly ok: false; readonly reload?: boolean };

const joinPromptReadError =
  "Lorebay couldn’t check that tool right now. Try again.";

function joinPromptEndpoint(
  webBase: string,
  namespaceSlug: string,
  spaceSlug: string,
  tool: JoinPromptTool,
): string {
  const url = new URL(webBase.replace(/\/+$/u, "") + "/web/join-prompt");
  url.searchParams.set("namespace", namespaceSlug);
  url.searchParams.set("space", spaceSlug);
  url.searchParams.set("tool", tool);
  // Another server has no connection of this tool yet, so its step is needed even when live.
  url.searchParams.set("connect_step", "true");
  return url.toString();
}

async function fetchJoinPrompt(
  webBase: string,
  namespaceSlug: string,
  spaceSlug: string,
  tool: JoinPromptTool,
): Promise<FetchResult> {
  try {
    const response = await fetch(
      joinPromptEndpoint(webBase, namespaceSlug, spaceSlug, tool),
      { cache: "no-store" },
    );
    if (response.status === 401) return { ok: false, reload: true };
    if (!response.ok) return { ok: false };
    const parsed = joinPromptAnswer.safeParse(await response.json());
    if (!parsed.success) return { ok: false };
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

function isOwnServer(server: string, mcpAddress: string): boolean {
  const input = server.trim();
  if (!input) return true;
  const original = URL.parse(mcpAddress);
  if (!original) return true;
  const parsed = URL.parse(
    /^https?:\/\//iu.test(input) ? input : `https://${input}`,
  );
  return !parsed || parsed.host === original.host;
}

export function useJoinControl({
  namespace,
  memberSpaces,
  initialJoin,
  webBase,
  flowOpen,
  onReceipt,
}: {
  namespace: { slug: string; name: string };
  memberSpaces: readonly AgentMemberSpace[];
  initialJoin?: InitialJoin;
  webBase: string;
  flowOpen: boolean;
  onReceipt: (message: string) => void;
}) {
  const [spaceId, setSpaceId] = useState<string | undefined>(
    () => initialJoin?.spaceId,
  );
  const [prompts, setPrompts] = useState<Record<string, PromptEntry>>(() =>
    initialPrompts(initialJoin, memberSpaces),
  );
  const [view, setView] = useState<"prompt" | "connect">("prompt");
  const [toolId, setToolId] = useState<string | undefined>();
  const [connection, setConnection] = useState<ToolConnection>("ready");
  const [connectedTool, setConnectedTool] = useState<string | null>(
    initialJoin?.connectedTool ?? null,
  );
  const [server, setServer] = useState(() =>
    initialServer(initialJoin?.mcpAddress),
  );
  const [steps, setSteps] = useState<Record<string, string>>({});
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
      setConnectedTool(seedConnected);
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
    !currentPrompt || isOwnServer(server, currentPrompt.mcpAddress);

  function answerFor(code?: string): JoinPromptAnswer | undefined {
    if (!currentSpace || !currentPrompt) return undefined;
    return {
      space: {
        id: currentSpace.id,
        slug: currentSpace.slug,
        name: currentSpace.name,
      },
      join_code: "",
      mcp_address: currentPrompt.mcpAddress,
      prompt: currentPrompt.prompt,
      connect_step: code ? (steps[code] ?? null) : null,
      connected_tool: connectedTool,
    };
  }

  const toolOptions = {
    namespaceName: namespace.name,
    webBase,
    server,
  };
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

  const open = useCallback(
    (nextView: "prompt" | "connect") => {
      requestSeq.current += 1;
      setView(nextView);
      if (nextView === "prompt" && connectedTool) {
        setToolId(connectedTool);
        setConnection("connected");
      } else {
        setToolId(undefined);
        setConnection("ready");
      }
    },
    [connectedTool],
  );

  const onToolChange = useCallback(
    (id?: string) => {
      requestSeq.current += 1;
      setToolId(id);
      setConnection("ready");
      if (!id || !currentSpace) return;
      const parsed = joinPromptTool.safeParse(id);
      if (!parsed.success) return;
      const seq = requestSeq.current;
      const space = currentSpace;
      void (async () => {
        const result = await fetchJoinPrompt(
          webBase,
          namespace.slug,
          space.slug,
          parsed.data,
        );
        if (seq !== requestSeq.current) return;
        if (!result.ok) {
          failed(result);
          return;
        }
        const answer = result.answer;
        setPrompts((current) => ({
          ...current,
          [space.id]: {
            prompt: answer.prompt,
            mcpAddress: answer.mcp_address,
          },
        }));
        const step = answer.connect_step;
        if (step) {
          setSteps((current) => ({ ...current, [parsed.data]: step }));
        }
        if (answer.connected_tool === parsed.data) {
          setConnectedTool(parsed.data);
          setConnection(ownServer ? "connected" : "ready");
        } else {
          if (connectedTool === parsed.data) setConnectedTool(null);
          setConnection("ready");
        }
      })();
    },
    [connectedTool, currentSpace, failed, namespace.slug, ownServer, webBase],
  );

  const onCheck = useCallback(() => {
    if (!toolId || !currentSpace || !ownServer) return;
    const parsed = joinPromptTool.safeParse(toolId);
    if (!parsed.success) return;
    const seq = ++requestSeq.current;
    const space = currentSpace;
    const label = joinToolLabel(parsed.data);
    void (async () => {
      const result = await fetchJoinPrompt(
        webBase,
        namespace.slug,
        space.slug,
        parsed.data,
      );
      if (seq !== requestSeq.current) return;
      if (!result.ok) {
        failed(result);
        return;
      }
      const answer = result.answer;
      setPrompts((current) => ({
        ...current,
        [space.id]: {
          prompt: answer.prompt,
          mcpAddress: answer.mcp_address,
        },
      }));
      const step = answer.connect_step;
      if (step) {
        setSteps((current) => ({ ...current, [parsed.data]: step }));
      }
      if (answer.connected_tool === parsed.data) {
        setConnection("connected");
        setConnectedTool(parsed.data);
      } else {
        if (connectedTool === parsed.data) setConnectedTool(null);
        onReceipt(
          `${label} hasn’t connected yet. Finish signing in from ${label}, then check again.`,
        );
      }
    })();
  }, [
    connectedTool,
    currentSpace,
    failed,
    namespace.slug,
    onReceipt,
    ownServer,
    toolId,
    webBase,
  ]);

  const onTargetChange = useCallback(
    (id: string) => {
      if (id === spaceId) return;
      const space = memberSpaces.find((entry) => entry.id === id);
      if (!space) return;
      const requested = toolId ?? connectedTool ?? "other";
      const parsed = joinPromptTool.safeParse(requested);
      if (!parsed.success) return;
      const seq = ++requestSeq.current;
      void (async () => {
        const result = await fetchJoinPrompt(
          webBase,
          namespace.slug,
          space.slug,
          parsed.data,
        );
        if (seq !== requestSeq.current) return;
        if (!result.ok) {
          failed(result);
          return;
        }
        const answer = result.answer;
        setPrompts((current) => ({
          ...current,
          [space.id]: {
            prompt: answer.prompt,
            mcpAddress: answer.mcp_address,
          },
        }));
        setSpaceId(space.id);
        const step = answer.connect_step;
        if (step) {
          setSteps((current) => ({ ...current, [parsed.data]: step }));
        }
        if (toolId) {
          if (answer.connected_tool) {
            setConnectedTool(answer.connected_tool);
            if (ownServer && answer.connected_tool === toolId)
              setConnection("connected");
          } else if (toolId === connectedTool) {
            setConnectedTool(null);
            setConnection("ready");
          }
        } else {
          setConnectedTool(answer.connected_tool);
          if (!answer.connected_tool) setConnection("ready");
        }
      })();
    },
    [
      connectedTool,
      failed,
      memberSpaces,
      namespace.slug,
      ownServer,
      spaceId,
      toolId,
      webBase,
    ],
  );

  const onServerChange = useCallback(
    (next: string) => {
      if (next === server) return;
      requestSeq.current += 1;
      setServer(next);
      const own = !currentPrompt || isOwnServer(next, currentPrompt.mcpAddress);
      setConnection(own && toolId === connectedTool ? "connected" : "ready");
    },
    [connectedTool, currentPrompt, server, toolId],
  );

  const onConnectStart = useCallback(() => {
    requestSeq.current += 1;
    setConnection("waiting");
  }, []);

  const onAdmin = useCallback(() => {
    requestSeq.current += 1;
    setConnection("admin");
  }, []);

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

  const joinValue =
    target && currentSpace && currentPrompt
      ? {
          targets,
          target,
          connected: connectedTool !== null,
          connectedTool: connectedTool
            ? joinToolLabel(connectedTool)
            : undefined,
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
            connection,
            ownServer,
            onToolChange,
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
