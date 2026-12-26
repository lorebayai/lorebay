"use server";

import type { Translate } from "@lorebay/ui/messages";
import { getTranslations } from "next-intl/server";
import { z } from "zod";

import type { WebMessageKey } from "../../../messages";
import type { Surface } from "../../api/discovery";
import {
  changeSpaceLayout,
  getSpaceLayout,
  hideSetupCard,
  type SpaceLayoutAnswer,
} from "../../api/layouts";
import { addSpacePin, moveSpacePin, removeSpacePin } from "../../api/pins";
import { taskId } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { dismissFailed } from "../../views/spaces/spaces/space-overview/model";
import { answerAction } from "./answer-action";

const ids = {
  namespace: z.uuid(),
  space: z.uuid(),
  idempotencyKey: z.uuidv7(),
};
const saveSchema = changeSpaceLayout.input.strict().extend(ids);
const setupCardSchema = hideSetupCard.input.strict().extend(ids);
const unpinSchema = removeSpacePin.input
  .strict()
  .extend({ ...ids, record: z.uuid().or(taskId) });
const pinSchema = z.strictObject({
  ...unpinSchema.shape,
  place: moveSpacePin.input.shape.place.optional(),
  moveKey: z.uuidv7().optional(),
  version: addSpacePin.input.shape.version,
  kind: z.literal("live-view").optional(),
});

type LayoutConflict = {
  title: string;
  /** The revision the refusal named; Save mine saves over it and no later one. */
  revision: number;
  theirs: SpaceLayoutAnswer;
};

export type SaveLayoutResult =
  | ActionResult<SpaceLayoutAnswer>
  | { ok: false; code: "layout.changed"; conflict: LayoutConflict };

async function ensureReleased(surface: Surface, t: Translate): Promise<void> {
  await requireViewer(await requestAddress());
  if (!isReleased(surface, await readReleasedSurfaces())) {
    const error = new WebApiError(
      403,
      "access.denied",
      "problem",
      t("web.spaces.spaceLayout.unavailableOnServer"),
    );
    error.messageKey = "web.spaces.spaceLayout.unavailableOnServer";
    throw error;
  }
}

async function actionAnswer<T>(
  run: () => Promise<T>,
  unavailable: string | { detail: string; messageKey: WebMessageKey },
): Promise<ActionResult<T>> {
  const result = await answerAction(run, unavailable);
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    messageKey: result.messageKey,
  };
}

export async function saveLayoutAction(
  input: z.input<typeof saveSchema>,
): Promise<SaveLayoutResult> {
  const checked = saveSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...save } = checked.data;
  const t = await getTranslations();
  type Saved = { layout: SpaceLayoutAnswer } | { conflict: LayoutConflict };
  const answer = await actionAnswer<Saved>(
    async () => {
      await ensureReleased("overview", t);
      try {
        return {
          layout: await call(changeSpaceLayout, save, { idempotencyKey }),
        };
      } catch (error) {
        if (!(error instanceof WebApiError) || error.code !== "layout.changed")
          throw error;
        const revision = z.int().safeParse(error.members?.revision);
        const { namespace, space } = save;
        // Without their layout there is no choice to offer, so the refusal's sentence stands.
        const theirs = await call(getSpaceLayout, { namespace, space }).catch(
          () => undefined,
        );
        if (!revision.success || !theirs) throw error;
        const title = error.detail ?? t("web.spaces.spaceLayout.layoutChanged");
        return { conflict: { title, revision: revision.data, theirs } };
      }
    },
    {
      detail: t("web.spaces.spaceLayout.saveFailed"),
      messageKey: "web.spaces.spaceLayout.saveFailed",
    },
  );
  if (!answer.ok) return answer;
  return "layout" in answer.value
    ? { ok: true, value: answer.value.layout }
    : { ok: false, code: "layout.changed", conflict: answer.value.conflict };
}

export async function hideSetupCardAction(
  input: z.input<typeof setupCardSchema>,
): Promise<ActionResult<SpaceLayoutAnswer["setup_card"]>> {
  const checked = setupCardSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...change } = checked.data;
  const t = await getTranslations();
  return actionAnswer(
    async () => {
      await ensureReleased("overview", t);
      const answer = await call(hideSetupCard, change, { idempotencyKey });
      return answer.setup_card;
    },
    !change.hidden
      ? {
          detail: t("web.spaces.spaceLayout.showGetStartedFailed"),
          messageKey: "web.spaces.spaceLayout.showGetStartedFailed",
        }
      : change.for_everyone
        ? {
            detail: dismissFailed(t),
            messageKey: "web.spaces.getStarted.dismissFailed",
          }
        : {
            detail: t("web.spaces.spaceLayout.hideGetStartedFailed"),
            messageKey: "web.spaces.spaceLayout.hideGetStartedFailed",
          },
  );
}

export async function unpinAction(
  input: z.input<typeof unpinSchema>,
): Promise<ActionResult> {
  const checked = unpinSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...pin } = checked.data;
  const t = await getTranslations();
  return actionAnswer(
    async () => {
      await ensureReleased("pins", t);
      try {
        await call(removeSpacePin, pin, { idempotencyKey });
      } catch (error) {
        // Gone already is what was asked.
        if (!(error instanceof WebApiError) || error.code !== "pin.not_pinned")
          throw error;
      }
      return undefined;
    },
    {
      detail: t("web.spaces.unpin.failed"),
      messageKey: "web.spaces.unpin.failed",
    },
  );
}

/** Pins a record, or undoes an unpin when given a place. A pin that comes back out of place answers why. */
export async function pinAction(
  input: z.input<typeof pinSchema>,
): Promise<ActionResult<string | undefined>> {
  const checked = pinSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, moveKey, version, kind, place, ...pin } =
    checked.data;
  const t = await getTranslations();
  const fallbackKey =
    place !== undefined
      ? "web.spaces.unpin.undoFailed"
      : "web.spaces.unpin.updateFailed";
  return actionAnswer(
    async () => {
      await ensureReleased("pins", t);
      const { record: target, ...scope } = pin;
      const addTarget =
        kind === "live-view"
          ? `/${scope.namespace}/${scope.space}/tasks/${target}/live`
          : target;
      await call(
        addSpacePin,
        { ...scope, target: addTarget, version },
        { idempotencyKey },
      );
      if (place !== undefined && moveKey !== undefined) {
        try {
          await call(
            moveSpacePin,
            { ...pin, place },
            { idempotencyKey: moveKey },
          );
        } catch (error) {
          if (!(error instanceof WebApiError)) throw error;
          // Fewer pins than the place means others went meanwhile, so the end is the nearest one.
          if (error.code === "pin.place_out_of_range") return undefined;
          return error.detail;
        }
      }
      return undefined;
    },
    {
      detail: t(fallbackKey),
      messageKey: fallbackKey,
    },
  );
}
