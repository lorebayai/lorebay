import type { ActionResult } from "../../shell/action-result";

/** Runs a Server Action, answering a dropped connection as unavailable. */
export async function networkResult<T extends ActionResult<unknown>>(
  run: () => Promise<T>,
  detail: string,
) {
  try {
    return await run();
  } catch (error) {
    if (
      !(
        error instanceof TypeError &&
        /^(?:failed to fetch|fetch failed|load failed|network(?:error| error))/i.test(
          error.message,
        )
      ) &&
      !(error instanceof DOMException && error.name === "NetworkError")
    )
      throw error;
    return { ok: false as const, code: "unavailable", detail };
  }
}
