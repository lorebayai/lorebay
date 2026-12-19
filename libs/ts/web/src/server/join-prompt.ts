import "server-only";

import { getJoinPrompt, type JoinPromptAnswer } from "../api/space-settings";
import { call, WebApiError } from "./caller";

/** Reads a space's join prompt, falling back when the lead has no live sign-in. */
export async function readJoinPrompt(
  namespace: string,
  space: string,
): Promise<JoinPromptAnswer> {
  try {
    return await call(getJoinPrompt, { namespace, space });
  } catch (error) {
    // getJoinPrompt without ?tool returns 422 validation.failed (InvalidTool)
    // when the lead has no live tool; fall back to `other` without saving it.
    if (
      error instanceof WebApiError &&
      error.status === 422 &&
      error.code === "validation.failed"
    ) {
      const fallback = await call(getJoinPrompt, {
        namespace,
        space,
        tool: "other",
      });
      return { ...fallback, connect_step: null };
    }
    throw error;
  }
}
