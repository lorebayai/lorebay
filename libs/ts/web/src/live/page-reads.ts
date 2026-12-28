import { isUnansweredStatus, SessionEndedError } from "../shell/action-result";
import { defaultWebSettings } from "../web-settings";
import { latestNavigation } from "./navigation-start";
import {
  actionSessionHeader,
  pageDraftHeader,
  pageReaderHeader,
  readerChangedHeader,
} from "./session-headers";
import { shareSessionRevision } from "./session-revision";

let signedInPage:
  | {
      base: string;
      reader: string;
      hasDraft: () => boolean;
      readGuard?: () => () => boolean;
      onEnded: (changed: boolean) => boolean;
    }
  | undefined;

export function bindPageReader(page: NonNullable<typeof signedInPage>) {
  signedInPage = page;
  return () => {
    if (signedInPage === page) signedInPage = undefined;
  };
}

export function sessionAddress(base: string, reader: string): URL {
  const url = new URL(base + "/web/counts");
  url.searchParams.set("reader", reader);
  return url;
}

function readRetryMs(
  key: "retryFirst" | "retryLongest",
  fallback: number,
): number {
  if (typeof document === "undefined") return fallback;
  const raw = document.documentElement.dataset[key];
  const parsed = raw === undefined ? NaN : Number(raw);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
}

export function firstRetryMs(): number {
  return readRetryMs("retryFirst", defaultWebSettings.live.reconnectFirstMs);
}

export function nextRetryMs(delay: number): number {
  const longest = readRetryMs(
    "retryLongest",
    defaultWebSettings.live.reconnectLongestMs,
  );
  return Math.min(delay * 2, Math.max(longest, firstRetryMs()));
}

/** Waits, or less where the browser says the network is back. */
export function pause(ms: number) {
  return new Promise<void>((resolve) => {
    function done() {
      clearTimeout(timer);
      window.removeEventListener("online", done);
      resolve();
    }
    const timer = setTimeout(done, ms);
    window.addEventListener("online", done);
  });
}

/** Waits for the Flight root row, `0:`; Next loads in full the address of an answer cut before it. */
async function rootRow(response: Response) {
  const reader = response.clone().body?.getReader();
  const decoder = new TextDecoder();
  let text = "";
  while (reader && !/^0:.*\n/m.test(text)) {
    const { done, value } = await reader.read();
    if (done) break;
    text += decoder.decode(value, { stream: true });
  }
  void reader?.cancel();
}

/** Asks without following: a redirect to another origin fails as a drop does, though the server answers. */
async function answersWithRedirect(
  send: typeof fetch,
  input: RequestInfo | URL,
  init: RequestInit | undefined,
) {
  const answer = await send(input, { ...init, redirect: "manual" }).catch(
    () => undefined,
  );
  void answer?.body?.cancel();
  return answer?.type === "opaqueredirect";
}

/** Keeps a router's page read pending until the server answers it, sending it again as needed. */
export function holdPageReads(): void {
  shareSessionRevision();
  const send = window.fetch.bind(window);
  // Next turns a failed read into a full load, and offline that ends on the browser's error page.
  window.fetch = async (input, init) => {
    const method =
      init?.method ?? (input instanceof Request ? input.method : "GET");
    const headers = new Headers(init?.headers);
    const page = signedInPage;
    if (headers.has("next-action")) {
      if (page) {
        headers.set(pageReaderHeader, page.reader);
        if (page.hasDraft()) headers.set(pageDraftHeader, "1");
      }
      const response = await send(input, { ...init, headers });
      shareSessionRevision();
      if (!page) return response;
      const refusal = response.headers.get(actionSessionHeader);
      const redirect = response.headers.get("x-action-redirect")?.split(";")[0];
      const next = redirect ? URL.parse(redirect, page.base) : null;
      const ended =
        refusal === "ended" ||
        next?.searchParams.get("notice") === "session.ended";
      if (
        signedInPage === page &&
        (ended || refusal === "changed") &&
        page.onEnded(refusal === "changed")
      ) {
        void response.body?.cancel();
        throw new SessionEndedError("You’re signed out here.");
      }
      return response;
    }
    // Only a read is held, so no write is sent twice; a failed prefetch is harmless.
    if (
      !["GET", "HEAD"].includes(method.toUpperCase()) ||
      !headers.has("rsc") ||
      headers.has("next-router-prefetch")
    )
      return send(input, init);
    const url = input instanceof Request ? input.url : input;
    const { pathname } = new URL(url, window.location.href);
    let redirectedBefore = false;
    for (let delay = firstRetryMs(); ; delay = nextRetryMs(delay)) {
      if (init?.signal?.aborted) throw init.signal.reason;
      const readStillAllowed = page?.readGuard?.();
      if (readStillAllowed?.() === false) {
        await pause(delay);
        continue;
      }
      let response: Response | undefined;
      try {
        response = await send(input, init);
        if (!isUnansweredStatus(response.status)) {
          // A page not yet on screen streams, so its loading state shows; other reads arrive whole.
          const arriving =
            pathname === latestNavigation().to &&
            pathname !== window.location.pathname;
          await (arriving ? rootRow(response) : response.clone().arrayBuffer());
          let accepted = true;
          if (
            page &&
            signedInPage === page &&
            readStillAllowed?.() !== false &&
            page.hasDraft()
          ) {
            // The render may carry a sign-in redirect before the sign-out signal arrives.
            const answer = await send(sessionAddress(page.base, page.reader), {
              cache: "no-store",
              signal: init?.signal,
            }).catch(() => undefined);
            accepted = answer?.status === 204;
            if (
              answer?.status === 401 &&
              signedInPage === page &&
              readStillAllowed?.() !== false
            )
              page.onEnded(answer.headers.has(readerChangedHeader));
          }
          if (accepted && readStillAllowed?.() !== false) return response;
          void response.body?.cancel();
        }
      } catch (error) {
        if (init?.signal?.aborted) throw error;
        // Refused twice while the server answers is no drop: only a full load can follow it.
        const redirected =
          !response && (await answersWithRedirect(send, input, init));
        if (redirected && redirectedBefore) throw error;
        redirectedBefore = redirected;
      }
      await pause(delay);
    }
  };
}
