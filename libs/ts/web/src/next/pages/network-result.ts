import {
  draftSignedOutKey,
  droppedWrite,
  isDroppedConnection,
  SessionEndedError,
  type ActionResult,
} from "../../shell/action-result";

/** Runs a Server Action, answering a dropped connection as unavailable. */
export async function networkResult<T extends ActionResult<unknown>>(
  run: () => Promise<T>,
) {
  try {
    return await run();
  } catch (error) {
    if (error instanceof SessionEndedError)
      return {
        ok: false as const,
        code: "session.ended",
        detail: error.message,
        messageKey: draftSignedOutKey,
      };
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
