import { WebApiError } from "../../server/caller";

export function isConfirmPreviewError(error: unknown): error is WebApiError {
  return (
    error instanceof WebApiError &&
    error.kind === "problem" &&
    error.status === 422 &&
    Boolean(error.fieldErrors?.some(({ field }) => field === "confirm"))
  );
}

export function parseConfirmPreview<T>(
  preview: unknown,
  parse: (value: unknown) => T,
): T {
  try {
    return parse(preview);
  } catch {
    throw new WebApiError(422, "server.invalid_answer", "invalid_answer");
  }
}
