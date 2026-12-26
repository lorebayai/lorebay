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
  type JoinPromptAnswer,
  type JoinPromptTool,
} from "../../api/space-settings";

export type RequestWhy = "load" | "wait" | "check";
export type RequestState = "pending" | "failed" | "done";
export type JoinRequest = {
  readonly id: number;
  readonly spaceId: string;
  readonly tool: JoinPromptTool | undefined;
  readonly keep: boolean;
  readonly why: RequestWhy;
};
export type AnswerState = {
  readonly spaceId: string;
  readonly tool: JoinPromptTool | undefined;
  readonly data: JoinPromptAnswer;
};
export type FetchResult =
  | { readonly ok: true; readonly answer: JoinPromptAnswer }
  | { readonly ok: false; readonly reload?: boolean };

export function joinPromptEndpoint(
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

export async function fetchJoinPrompt(
  webBase: string,
  namespaceId: string,
  spaceId: string,
  tool: JoinPromptTool | undefined,
  keep: boolean,
): Promise<FetchResult> {
  try {
    const res = await fetch(
      joinPromptEndpoint(webBase, namespaceId, spaceId, tool, keep),
      { cache: "no-store" },
    );
    if (res.status === 401) return { ok: false, reload: true };
    if (!res.ok) return { ok: false };
    const parsed = joinPromptAnswer.safeParse(await res.json());
    return parsed.success && parsed.data.space.id === spaceId
      ? { ok: true, answer: parsed.data }
      : { ok: false };
  } catch {
    return { ok: false };
  }
}

/** Keeps one join-prompt request at a time, cancelling older answers by ID. */
export function useJoinRequest({
  namespaceId,
  webBase,
  initialRequest,
  initialAnswer,
  onAnswer,
}: {
  namespaceId: string;
  webBase: string;
  initialRequest?: () => JoinRequest | undefined;
  initialAnswer?: () => AnswerState | undefined;
  onAnswer?: (req: JoinRequest, data: JoinPromptAnswer) => void;
}) {
  const [request, setRequest] = useState<JoinRequest | undefined>(() =>
    initialRequest?.(),
  );
  const [state, setState] = useState<RequestState>(() =>
    request ? "pending" : "done",
  );
  const [answer, setAnswer] = useState<AnswerState | undefined>(() =>
    initialAnswer?.(),
  );
  const currentId = useRef(0);

  const send = useCallback(
    (
      spaceId: string,
      tool: JoinPromptTool | undefined,
      keep: boolean,
      why: RequestWhy,
    ) => {
      setRequest((prev) => ({
        id: (prev?.id ?? 0) + 1,
        spaceId,
        tool,
        keep,
        why,
      }));
      setState("pending");
    },
    [],
  );
  const retry = useCallback(() => {
    setRequest((prev) => (prev ? { ...prev, id: prev.id + 1 } : prev));
    setState((prev) => (prev === "failed" ? "pending" : prev));
  }, []);
  const replace = useCallback((next: AnswerState | undefined) => {
    setAnswer(next);
    setRequest(undefined);
    setState("done");
  }, []);
  const clear = useCallback(() => {
    setAnswer(undefined);
    setRequest(undefined);
    setState("done");
  }, []);
  const cancel = useCallback(() => {
    setRequest((prev) => (prev ? { ...prev, id: prev.id + 1 } : prev));
    setState("done");
  }, []);

  const take = useEffectEvent((req: JoinRequest, data: JoinPromptAnswer) => {
    setAnswer({ spaceId: req.spaceId, tool: req.tool, data });
    setState("done");
    onAnswer?.(req, data);
  });

  useEffect(() => {
    currentId.current = request?.id ?? 0;
    if (!request || state !== "pending") return;
    let active = true;
    void fetchJoinPrompt(
      webBase,
      namespaceId,
      request.spaceId,
      request.tool,
      request.keep,
    ).then((result) => {
      if (!active || request.id !== currentId.current) return;
      if (!result.ok) {
        if (result.reload) window.location.reload();
        else setState("failed");
        return;
      }
      take(request, result.answer);
    });
    return () => {
      active = false;
    };
  }, [namespaceId, request, state, webBase]);

  return { request, state, answer, send, retry, replace, clear, cancel };
}
