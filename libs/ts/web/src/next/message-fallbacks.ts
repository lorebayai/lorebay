import type { IntlError } from "use-intl";

/** Logs a message that could not be drawn; the story sweep fails on the line. */
export function reportMessageError(error: IntlError): void {
  console.error(error);
}

/** Draws nothing, so that no person reads a message key. */
export const noMessage = (): string => "";
