import { z } from "zod";

import { newIdempotencyKey } from "../../shell/action-result";

const spaceSelection = z.array(z.string());
const key = z.uuidv7();

export type AcceptAttempt = { spaces: string[]; key: string };

export function acceptAttempt(form: FormData, previous?: AcceptAttempt) {
  const parsed = spaceSelection.safeParse(form.getAll("spaces"));
  if (!parsed.success) return;
  const spaces = parsed.data.sort();
  return {
    spaces,
    key: submissionKey(
      form,
      JSON.stringify(spaces) === JSON.stringify(previous?.spaces)
        ? previous?.key
        : undefined,
    ),
  };
}

export function submissionKey(form: FormData, previous?: string) {
  return (
    key.safeParse(form.get("idempotencyKey")).data ??
    key.safeParse(previous).data ??
    newIdempotencyKey()
  );
}
