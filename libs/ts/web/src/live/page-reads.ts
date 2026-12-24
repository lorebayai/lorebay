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

/** Keeps a router's page read pending until the server answers it, sending it again as needed. */
export function holdPageReads(): void {
  const send = window.fetch.bind(window);
  // Next turns a failed read into a full load, and offline that ends on the browser's error page.
  window.fetch = async (input, init) => {
    const headers = new Headers(init?.headers);
    // A Server Action has no `rsc` header, so no write is sent twice; a failed prefetch is harmless.
    if (!headers.has("rsc") || headers.has("next-router-prefetch"))
      return send(input, init);
    const url = input instanceof Request ? input.url : input;
    const { pathname } = new URL(url, window.location.href);
    for (let delay = firstRetryMs; ; delay = nextRetryMs(delay)) {
      try {
        const response = await send(input, init);
        if (!isUnansweredStatus(response.status)) {
          // A page not yet on screen streams, so its loading state shows; other reads arrive whole.
          const arriving =
            pathname === latestNavigation().to &&
            pathname !== window.location.pathname;
          if (!arriving) await response.clone().arrayBuffer();
          return response;
        }
      } catch (error) {
        if (init?.signal?.aborted) throw error;
      }
      await pause(delay);
    }
  };
}
