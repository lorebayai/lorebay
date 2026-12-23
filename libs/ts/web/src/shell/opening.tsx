"use client";

import { useContext, useEffect, useRef } from "react";

import type { SeenMark } from "../api/catch-up";
import { isReleased } from "../capabilities";
import { newIdempotencyKey } from "./action-result";
import { FrameWebBase } from "./app-frame";
import { FrameContext } from "./frame-context";

export function Opening({
  namespace,
  space,
  object,
  request,
}: {
  namespace: string;
  space: string;
  object: Extract<SeenMark, { kind: "open" }>["object"];
  request?: string;
}) {
  const base = useContext(FrameWebBase);
  const released = useContext(FrameContext)?.frame.released;
  const available =
    released !== undefined && isReleased("seen_state", released);
  const body = JSON.stringify({
    namespace,
    space,
    mark: { kind: "open", object, request: request ?? null },
  });
  const posted = useRef(new Set<string>());
  useEffect(() => {
    if (!available || !base || posted.current.has(body)) return;
    posted.current.add(body);
    void fetch(`${base}/web/seen-marks`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "X-Lorebay-Request": "1",
      },
      body,
      keepalive: true,
    }).catch(() => undefined);
  }, [available, base, body]);
  return null;
}

/** Tells Core that the person an item waits on has it on screen. */
export function OpenedSignal({
  namespace,
  request,
  task,
}: { namespace: string } & (
  { request: string; task?: never } | { task: string; request?: never }
)) {
  const base = useContext(FrameWebBase);
  const released = useContext(FrameContext)?.frame.released;
  const available =
    released !== undefined && isReleased("opened_signal", released);
  const body = JSON.stringify({ namespace, request, task });
  const sent = useRef(new Set<string>());
  useEffect(() => {
    if (!available || !base) return;
    // A page loaded in a background tab is not on screen until it is shown.
    const send = () => {
      if (document.visibilityState !== "visible" || sent.current.has(body))
        return;
      sent.current.add(body);
      void postOpening(`${base}/web/openings`, body, newIdempotencyKey());
    };
    send();
    document.addEventListener("visibilitychange", send);
    return () => {
      document.removeEventListener("visibilitychange", send);
    };
  }, [available, base, body]);
  return null;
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
