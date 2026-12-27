"use client";

import { useEffectEvent, useLayoutEffect } from "react";
import { z } from "zod";

import { hintKinds, type HintKind } from "../routes";
import { useWebSettings } from "../shell/web-settings";
import { latestNavigation } from "./navigation-start";
import { firstRetryMs, nextRetryMs } from "./page-reads";
import { liveStreamAddress, type LiveScope } from "./scope";

// These kinds stay within the one-second page budget even when HINT_GAP is higher.
const timeSensitiveHints = new Set<LiveHint["kind"]>([
  "inbox",
  "display",
  "feed",
  "access",
  "members",
  "scope_lost",
  "resync",
  "open",
]);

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
const resyncData = z.object({
  scopes: z.array(
    z.enum(["person", "tenant", "space", "live_view", "switcher"]),
  ),
});

type LiveHintScope = {
  scope: z.output<typeof resyncData>["scopes"][number];
  at?: number;
};
export type LiveHint = {
  kind: HintKind | "open" | "resync" | "scope_lost" | "stream_error";
  scopes: readonly LiveHintScope[];
};

type HintBatch = {
  sentAt?: number;
  timer?: ReturnType<typeof setTimeout>;
  scopes: Map<string | number, LiveHintScope>;
};

function eventJson(data: unknown): unknown {
  if (typeof data !== "string") return undefined;
  try {
    return JSON.parse(data);
  } catch {
    return undefined;
  }
}

/** Says how long ago the page's read can have begun, so the stream sends what the page missed. */
function withReadAge(url: string): string {
  const age = Math.ceil(performance.now() - latestNavigation().at);
  // The routes take a 32-bit number.
  return `${url}&read_ms_ago=${String(Math.min(age, 2 ** 32 - 1))}`;
}

/** Observes the current scope and backs off between the configured reconnect waits. */
export function useLiveStream(
  scope: LiveScope,
  onHint: (hint: LiveHint) => void,
  basePath = "",
  reader?: string,
): void {
  const hintGapMs = useWebSettings().live.hintGapMs;
  const address = scope.namespace ? basePath + liveStreamAddress(scope) : null;
  const deliver = useEffectEvent(onHint);

  useLayoutEffect(() => {
    if (!address) return;
    const url = address;

    const batches = new Map<LiveHint["kind"], HintBatch>();
    let source: EventSource | undefined;
    let reconnectTimer: ReturnType<typeof setTimeout> | undefined;
    let delay = firstRetryMs();
    let gap = false;

    function send(
      kind: LiveHint["kind"],
      scopes: readonly LiveHintScope[] = [],
    ) {
      const batch: HintBatch = batches.get(kind) ?? { scopes: new Map() };
      batches.set(kind, batch);
      for (const scope of scopes)
        batch.scopes.set(
          scope.scope === "switcher" ? (scope.at ?? "switcher") : scope.scope,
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

      const gapMs = timeSensitiveHints.has(kind)
        ? Math.min(hintGapMs, 1_000)
        : hintGapMs;
      const remaining =
        batch.sentAt === undefined
          ? 0
          : batch.sentAt + gapMs - performance.now();
      if (remaining > 0) batch.timer = setTimeout(flush, Math.ceil(remaining));
      else flush();
    }

    function connect() {
      // After a dropped connection the page rereads by itself, so only a first one asks.
      const current = new EventSource(gap ? url : withReadAge(url));
      source = current;
      let opened = false;

      function reconnect(kind: "resync" | "scope_lost" | "stream_error") {
        if (source !== current) return;
        current.close();
        source = undefined;
        reconnectTimer = setTimeout(connect, delay);
        delay = nextRetryMs(delay);
        gap = true;
        // A queued hint would refresh the page while offline; the resync after reconnecting covers it.
        for (const { timer } of batches.values()) clearTimeout(timer);
        batches.clear();
        send(kind);
      }

      current.addEventListener("open", () => {
        if (source !== current) return;
        opened = true;
        delay = firstRetryMs();
        if (gap) {
          gap = false;
          send("resync");
        } else send("open");
      });
      current.addEventListener("end", ({ data }: MessageEvent<unknown>) => {
        const end = z.object({ reason: z.string() }).safeParse(eventJson(data));
        reconnect(end.data?.reason === "scope_lost" ? "scope_lost" : "resync");
      });
      current.addEventListener("error", () => {
        reconnect(opened ? "resync" : "stream_error");
      });
      current.addEventListener("resync", ({ data }: MessageEvent<unknown>) => {
        if (source !== current) return;
        const parsed = resyncData.safeParse(eventJson(data));
        send(
          "resync",
          parsed.data?.scopes.map((scope) => ({ scope })),
        );
      });
      current.addEventListener("hint", ({ data }: MessageEvent<unknown>) => {
        if (source !== current) return;
        const parsed = eventData.safeParse(eventJson(data));
        if (!parsed.success) return;

        const { kinds, ...scope } = parsed.data;
        for (const value of kinds) {
          const kind = knownKind.safeParse(value);
          if (kind.success) send(kind.data, [scope]);
        }
      });
    }

    connect();
    return () => {
      source?.close();
      source = undefined;
      clearTimeout(reconnectTimer);
      for (const { timer } of batches.values()) clearTimeout(timer);
    };
  }, [address, hintGapMs, reader]);
}
