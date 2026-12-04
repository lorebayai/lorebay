"use client";

import { useEffectEvent, useLayoutEffect, useRef } from "react";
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

type EventScope = z.output<typeof eventScope>;
type LiveHint = {
  kind: HintKind | "resync" | "stream_error";
  scopes: readonly EventScope[];
};

type HintBatch = {
  sentAt?: number;
  timer?: ReturnType<typeof setTimeout>;
  scopes: Map<string | number, EventScope>;
};

/** Observes the current scope and backs off from one to thirty seconds on reconnect. */
export function useLiveStream(
  scope: LiveScope,
  switcherSnapshot: object,
  onHint: (hint: LiveHint) => void,
  basePath = "",
): void {
  const address = scope.namespace ? basePath + liveStreamAddress(scope) : null;
  const deliver = useEffectEvent(onHint);
  const pendingFeed = useRef<HintBatch | null>(null);

  useLayoutEffect(() => {
    if (!address) return;
    const url = address;

    const batches = new Map<LiveHint["kind"], HintBatch>();
    let source: EventSource | undefined;
    let reconnectTimer: ReturnType<typeof setTimeout> | undefined;
    let delay = 1000;
    let gap = false;

    function send(kind: LiveHint["kind"], scope?: EventScope) {
      const batch: HintBatch = batches.get(kind) ?? { scopes: new Map() };
      batches.set(kind, batch);
      if (kind === "feed") pendingFeed.current = batch;
      if (scope)
        batch.scopes.set(
          scope.scope === "switcher" ? scope.at : scope.scope,
          scope,
        );
      if (batch.timer !== undefined) return;

      function flush() {
        batch.timer = undefined;
        batch.sentAt = performance.now();
        const scopes = [...batch.scopes.values()];
        batch.scopes.clear();
        deliver({ kind, scopes });
      }

      const remaining =
        batch.sentAt === undefined
          ? 0
          : batch.sentAt + 1000 - performance.now();
      if (remaining > 0) batch.timer = setTimeout(flush, Math.ceil(remaining));
      else flush();
    }

    function connect() {
      const current = new EventSource(url);
      source = current;
      let opened = false;

      function reconnect(kind: "resync" | "stream_error") {
        if (source !== current) return;
        current.close();
        source = undefined;
        reconnectTimer = setTimeout(connect, delay);
        delay = Math.min(delay * 2, 30_000);
        gap = true;
        send(kind);
      }

      current.addEventListener("open", () => {
        if (source !== current) return;
        opened = true;
        delay = 1000;
        if (gap) {
          gap = false;
          send("resync");
        }
      });
      current.addEventListener("end", () => {
        reconnect("resync");
      });
      current.addEventListener("error", () => {
        reconnect(opened ? "resync" : "stream_error");
      });
      current.addEventListener("resync", () => {
        if (source === current) send("resync");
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
          if (kind.success) send(kind.data, scope);
        }
      });
    }

    connect();
    return () => {
      source?.close();
      source = undefined;
      clearTimeout(reconnectTimer);
      for (const { timer } of batches.values()) clearTimeout(timer);
      pendingFeed.current = null;
    };
  }, [address]);

  useLayoutEffect(() => {
    const batch = pendingFeed.current;
    if (!batch?.scopes.size) return;
    for (const [key, scope] of batch.scopes) {
      if (scope.scope === "switcher") batch.scopes.delete(key);
    }
    if (!batch.scopes.size) {
      clearTimeout(batch.timer);
      batch.timer = undefined;
    }
  }, [switcherSnapshot]);
}
