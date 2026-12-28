import {
  droppedWrite,
  isDroppedConnection,
  type ActionResult,
} from "../../shell/action-result";

/** Runs a Server Action, answering a dropped connection as unavailable. */
export async function networkResult<T extends ActionResult<unknown>>(
  run: () => Promise<T>,
) {
  try {
    return await run();
  } catch (error) {
    if (!isDroppedConnection(error)) throw error;
    const dropped = droppedWrite();
    return {
      ok: false as const,
      code: "unavailable",
      detail: dropped.message,
      messageKey: dropped.messageKey,
    };
  }
}
