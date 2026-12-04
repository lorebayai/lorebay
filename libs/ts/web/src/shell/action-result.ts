/** The value or refusal returned to the browser by a Server Action. */
export type ActionResult<T = undefined> =
  { ok: true; value: T } | { ok: false; code: string; detail?: string };
