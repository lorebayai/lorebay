import { IntlErrorCode, type IntlError } from "use-intl/core";

/** Logs a message that could not be drawn; outside production a missing one also throws. */
export function reportMessageError(error: IntlError): void {
  console.error(error);
  // The build mode, which Next inlines, and not configuration.
  // eslint-disable-next-line no-restricted-properties
  const development = process.env.NODE_ENV !== "production";
  if (development && error.code === IntlErrorCode.MISSING_MESSAGE) throw error;
}

/** Draws nothing, so that no person reads a message key. */
export const noMessage = (): string => "";
