import { isUnansweredStatus } from "../shell/action-result";
import { latestNavigation } from "./navigation-start";

export const firstRetryMs = 1000;

export function nextRetryMs(delay: number): number {
  return Math.min(delay * 2, 30_000);
}

/** Waits, or less where the browser says the network is back. */
function pause(ms: number) {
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
  const send = window.fetch.bind(window);
  // Next turns a failed read into a full load, and offline that ends on the browser's error page.
  window.fetch = async (input, init) => {
    const method =
      init?.method ?? (input instanceof Request ? input.method : "GET");
    const headers = new Headers(init?.headers);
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
    for (let delay = firstRetryMs; ; delay = nextRetryMs(delay)) {
      let response: Response | undefined;
      try {
        response = await send(input, init);
        if (!isUnansweredStatus(response.status)) {
          // A page not yet on screen streams, so its loading state shows; other reads arrive whole.
          const arriving =
            pathname === latestNavigation().to &&
            pathname !== window.location.pathname;
          await (arriving ? rootRow(response) : response.clone().arrayBuffer());
          return response;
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
