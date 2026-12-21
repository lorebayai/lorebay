"use client";

import { useContext, useEffect, useRef } from "react";

import type { SeenMark } from "../api/catch-up";
import { isReleased } from "../capabilities";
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
