"use client";

import { useContext, useEffect, useRef } from "react";

import type { SeenMark } from "../api/catch-up";
import { isReleased } from "../capabilities";
import { newIdempotencyKey } from "./action-result";
import { FrameWebBase } from "./app-frame";
import { FrameContext } from "./frame-context";

const pendingTaskOpenings = new Map<string, Set<Promise<void>>>();

export async function waitForTaskOpenings(namespace: string) {
  const pending = pendingTaskOpenings.get(namespace);
  if (pending) await Promise.all(pending);
}

export function Opening({
  namespace,
  space,
  object,
  request,
  base: baseOverride,
  released: releasedOverride,
}: {
  namespace: string;
  space: string;
  object: Extract<SeenMark, { kind: "open" }>["object"];
  request?: string;
  base?: string;
  released?: ReadonlySet<string>;
}) {
  const contextBase = useContext(FrameWebBase);
  const contextReleased = useContext(FrameContext)?.frame.released;
  const base = baseOverride ?? contextBase;
  const released = releasedOverride ?? contextReleased;
  const available =
    released !== undefined && isReleased("seen_state", released);
  const body = JSON.stringify({
    namespace,
    space,
    mark: { kind: "open", object, request: request ?? null },
  });
  useWhenShown(
    available && base ? `${base}/web/seen-marks` : undefined,
    body,
    postSeenMark,
  );
  return null;
}

/** Tells Core that the person an item waits on has it on screen. */
export function OpenedSignal({
  namespace,
  request,
  task,
  base: baseOverride,
  released: releasedOverride,
}: {
  namespace: string;
  base?: string;
  released?: ReadonlySet<string>;
} & ({ request: string; task?: never } | { task: string; request?: never })) {
  const contextBase = useContext(FrameWebBase);
  const contextReleased = useContext(FrameContext)?.frame.released;
  const base = baseOverride ?? contextBase;
  const released = releasedOverride ?? contextReleased;
  const available =
    released !== undefined && isReleased("opened_signal", released);
  const body = JSON.stringify({ namespace, request, task });
  useWhenShown(
    available && base ? `${base}/web/openings` : undefined,
    body,
    task ? sendTaskOpening : sendOpening,
  );
  return null;
}

/** Posts each body once, when the page is on screen: one loaded in a background tab isn't yet. */
function useWhenShown(
  url: string | undefined,
  body: string,
  post: (url: string, body: string) => void,
) {
  const sent = useRef(new Set<string>());
  useEffect(() => {
    if (!url) return;
    const send = () => {
      if (document.visibilityState !== "visible" || sent.current.has(body))
        return;
      sent.current.add(body);
      post(url, body);
    };
    send();
    document.addEventListener("visibilitychange", send);
    return () => {
      document.removeEventListener("visibilitychange", send);
    };
  }, [url, body, post]);
}

function postSeenMark(url: string, body: string) {
  void fetch(url, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "X-Lorebay-Request": "1",
    },
    body,
    keepalive: true,
  }).catch(() => undefined);
}

function sendOpening(url: string, body: string) {
  void postOpening(url, body, newIdempotencyKey());
}

function sendTaskOpening(url: string, body: string) {
  const { namespace } = JSON.parse(body) as { namespace: string };
  const pending =
    pendingTaskOpenings.get(namespace) ?? new Set<Promise<void>>();
  pendingTaskOpenings.set(namespace, pending);
  const opening = postOpening(url, body, newIdempotencyKey());
  pending.add(opening);
  void opening.finally(() => {
    pending.delete(opening);
    if (!pending.size) pendingTaskOpenings.delete(namespace);
  });
}

async function postOpening(url: string, body: string, key: string) {
  const deadline = Date.now() + 30_000;
  for (const wait of [1000, 2000, 4000, undefined]) {
    const response = await fetch(url, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "X-Lorebay-Request": "1",
        "Idempotency-Key": key,
      },
      body,
      keepalive: true,
    }).catch(() => undefined);
    if (response && response.status !== 503) return;
    if (wait === undefined || Date.now() + wait >= deadline) return;
    await new Promise((resolve) => setTimeout(resolve, wait));
  }
}
