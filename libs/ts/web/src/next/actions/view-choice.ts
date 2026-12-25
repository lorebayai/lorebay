"use server";

import { z } from "zod";

import { changeLiveViewChoice, liveViewChoice } from "../../api/view-choices";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import { newIdempotencyKey } from "../../shell/action-result";

const schema = z
  .strictObject({ namespace: liveSlug })
  .extend(liveViewChoice.partial().shape);

export async function saveLiveViewChoiceAction(
  input: z.input<typeof schema>,
): Promise<{ ok: boolean }> {
  const checked = schema.safeParse(input);
  if (!checked.success) return { ok: false };
  try {
    await requireViewer(await requestAddress());
    if (!isReleased("live_view", await readReleasedSurfaces()))
      return { ok: false };
    await call(changeLiveViewChoice, checked.data, {
      idempotencyKey: newIdempotencyKey(),
    });
    return { ok: true };
  } catch {
    return { ok: false };
  }
}
