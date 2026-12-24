import type { FileCopy } from "./file-record";

/** The words for a file whose work was declined or canceled, or nothing for any other state. */
export function workState(state: FileCopy["state"]): string | undefined {
  return state === "declined" || state === "canceled"
    ? `work ${state}`
    : undefined;
}
