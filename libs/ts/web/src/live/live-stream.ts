"use client";

import { useEffect, useEffectEvent } from "react";
import { z } from "zod";

import { hintKinds, type HintKind } from "../routes";
import { liveStreamAddress, type LiveScope } from "./scope";

const eventScope = z.discriminatedUnion("scope", [
  z.object({ scope: z.enum(["person", "tenant", "space", "live_view"]) }),
  z.object({
    scope: z.literal("switcher"),
    at: z.number().int().min(0).max(99),
  }),
]);

const eventData = z.intersection(
  eventScope,
  z.object({ kinds: z.array(z.string()) }),
);

const knownKind = z.enum(hintKinds);

export type LiveHint =
  | (z.output<typeof eventScope> & { kind: HintKind })
  | { kind: "resync" }
  | { kind: "stream_error" };

/** Observes the current scope and backs off from one to thirty seconds on reconnect. */
export function useLiveStream(
  scope: LiveScope,
  onHint: (hint: LiveHint) => void,
  basePath = "",
): void {
  const address = scope.namespace ? basePath + liveStreamAddress(scope) : null;
  const deliver = useEffectEvent(onHint);

  useEffect(() => {
    if (!address) return;
    const url = address;

    const lastHint = new Map<LiveHint["kind"], number>();
    let source: EventSource | undefined;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let delay = 1000;

    function send(hint: LiveHint) {
      const now = performance.now();
      const last = lastHint.get(hint.kind);
      if (last !== undefined && now - last < 1000) return;
      lastHint.set(hint.kind, now);
      deliver(hint);
    }

    function connect() {
      const current = new EventSource(url);
      source = current;
      let opened = false;

      function reconnect(hint: LiveHint) {
        if (source !== current) return;
        current.close();
        source = undefined;
        timer = setTimeout(connect, delay);
        delay = Math.min(delay * 2, 30_000);
        send(hint);
      }

      current.addEventListener("open", () => {
        if (source !== current) return;
        opened = true;
        delay = 1000;
      });
      current.addEventListener("end", () => {
        reconnect({ kind: "resync" });
      });
      current.addEventListener("error", () => {
        reconnect({ kind: opened ? "resync" : "stream_error" });
      });
      current.addEventListener("resync", () => {
        if (source === current) send({ kind: "resync" });
      });
      current.addEventListener("hint", ({ data }: MessageEvent<unknown>) => {
        if (source !== current || typeof data !== "string") return;
        let value: unknown;
        try {
          value = JSON.parse(data);
        } catch {
          return;
        }
        const parsed = eventData.safeParse(value);
        if (!parsed.success) return;

        const { kinds, ...scope } = parsed.data;
        for (const value of kinds) {
          const kind = knownKind.safeParse(value);
          if (kind.success) send({ ...scope, kind: kind.data });
        }
      });
    }

    connect();
    return () => {
      source?.close();
      source = undefined;
      clearTimeout(timer);
    };
  }, [address]);
}
