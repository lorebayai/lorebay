"use client";

import { useEffect, useEffectEvent } from "react";
import type { z } from "zod";

import { renewPreviewGrants } from "../../api/previews";

type Renewal =
  | ({ kind: "ok" } & z.output<typeof renewPreviewGrants.answer>)
  | { kind: "auth" | "missing" | "fault" };

export async function renewPreviewTokens(
  webBase: string,
  namespaceId: string,
  tokens: readonly string[],
  signal?: AbortSignal,
): Promise<Renewal> {
  try {
    const url = new URL("web/preview-renewals", webBase.replace(/\/?$/u, "/"));
    const response = await fetch(url, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "X-Lorebay-Request": "1",
      },
      cache: "no-store",
      redirect: "error",
      body: JSON.stringify({ namespace: namespaceId, tokens }),
      signal,
    });
    if (response.status === 401) return { kind: "auth" };
    if (response.status === 404) return { kind: "missing" };
    if (response.ok) {
      const answer = renewPreviewGrants.answer.safeParse(await response.json());
      if (answer.success && answer.data.items.length === tokens.length)
        return { kind: "ok", items: answer.data.items };
    }
  } catch {
    return { kind: "fault" };
  }
  return { kind: "fault" };
}

function refused(result: Renewal): boolean {
  return (
    result.kind === "auth" ||
    result.kind === "missing" ||
    (result.kind === "ok" &&
      result.items.some(
        (item) =>
          "refusal" in item && item.refusal.code === "previews.grant_refused",
      ))
  );
}

/** Renews grants for viewers that can still load parts and stops after a refusal. */
export function usePreviewRenewals({
  webBase,
  namespaceId,
  tokens,
  intervalMs,
  enabled,
  onRefused,
}: {
  webBase: string;
  namespaceId: string;
  tokens: readonly string[];
  intervalMs: number;
  enabled: boolean;
  onRefused: () => void;
}): void {
  const refresh = useEffectEvent(onRefused);
  const tokenKey = tokens.join("\0");

  useEffect(() => {
    if (!enabled || !tokenKey) return;
    const active = tokenKey.split("\0");
    const controller = new AbortController();
    let pending = false;

    async function tick() {
      if (pending) return;
      pending = true;
      const result = await renewPreviewTokens(
        webBase,
        namespaceId,
        active,
        controller.signal,
      );
      pending = false;
      if (!controller.signal.aborted && refused(result)) {
        clearInterval(timer);
        refresh();
      }
    }

    const timer = setInterval(() => void tick(), intervalMs);
    return () => {
      clearInterval(timer);
      controller.abort();
    };
  }, [enabled, intervalMs, namespaceId, tokenKey, webBase]);
}

/** Makes one renewal attempt so a tile can retry loading a still. */
export async function renewStillOnce(
  webBase: string,
  namespaceId: string,
  token: string,
  signal?: AbortSignal,
): Promise<"renewed" | "refused" | "fault"> {
  const result = await renewPreviewTokens(
    webBase,
    namespaceId,
    [token],
    signal,
  );
  if (refused(result)) return "refused";
  return result.kind === "ok" &&
    result.items[0] &&
    "expires_at" in result.items[0]
    ? "renewed"
    : "fault";
}
