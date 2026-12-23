"use server";

import { z } from "zod";

import {
  addHomeWidget,
  changeHomeTemplate,
  getHomeLayout,
  hideHomeSuggestion,
  homeWidgetSize,
  restoreHomeLayout,
  savedWidget,
  saveHomeLayout,
  type Home,
} from "../../api/home";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import { newIdempotencyKey } from "../../shell/action-result";

export type HomeWriteResult =
  | { ok: true; home: Home }
  | { ok: false; code: "changed"; home: Home }
  | { ok: false; code: "limit" | "failed" };

const scope = z.object({ namespace: liveSlug });
const saveSchema = scope.extend({
  revision: z.number().int().nonnegative(),
  widgets: z.array(savedWidget),
  pins: z.array(z.uuid()),
});
const addSchema = scope.extend({
  kind: z.string(),
  size: homeWidgetSize,
  from_space: z.string().optional(),
});
const templateSchema = scope.extend({ template: z.string() });

async function write(
  namespace: string,
  run: () => Promise<Home>,
): Promise<HomeWriteResult> {
  await requireViewer(await requestAddress());
  if (!isReleased("home", await readReleasedSurfaces()))
    return { ok: false, code: "failed" };
  try {
    return { ok: true, home: await run() };
  } catch (error) {
    if (!(error instanceof WebApiError) || error.kind !== "problem")
      return { ok: false, code: "failed" };
    if (error.code === "home.too_many_widgets")
      return { ok: false, code: "limit" };
    if (error.code !== "home.layout_changed")
      return { ok: false, code: "failed" };
    try {
      return {
        ok: false,
        code: "changed",
        home: await call(getHomeLayout, { namespace }),
      };
    } catch {
      return { ok: false, code: "failed" };
    }
  }
}

const key = () => ({ idempotencyKey: newIdempotencyKey() });

export async function saveHomeAction(
  input: z.input<typeof saveSchema>,
): Promise<HomeWriteResult> {
  const checked = saveSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "failed" };
  return write(checked.data.namespace, () =>
    call(saveHomeLayout, checked.data, key()),
  );
}

export async function addHomeWidgetAction(
  input: z.input<typeof addSchema>,
): Promise<HomeWriteResult> {
  const checked = addSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "failed" };
  const { namespace, kind, size, from_space } = checked.data;
  return write(namespace, () =>
    call(
      addHomeWidget,
      { namespace, add: { kind, size, from_space, filters: {} } },
      key(),
    ),
  );
}

export async function changeHomeTemplateAction(
  input: z.input<typeof templateSchema>,
): Promise<HomeWriteResult> {
  const checked = templateSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "failed" };
  return write(checked.data.namespace, () =>
    call(changeHomeTemplate, checked.data, key()),
  );
}

export async function restoreHomeAction(
  input: z.input<typeof scope>,
): Promise<HomeWriteResult> {
  const checked = scope.safeParse(input);
  if (!checked.success) return { ok: false, code: "failed" };
  return write(checked.data.namespace, () =>
    call(restoreHomeLayout, checked.data, key()),
  );
}

export async function dismissHomeSetupAction(
  input: z.input<typeof scope>,
): Promise<boolean> {
  const checked = scope.safeParse(input);
  if (!checked.success) return false;
  await requireViewer(await requestAddress());
  try {
    await call(
      hideHomeSuggestion,
      { ...checked.data, suggestion: "setup_line" },
      key(),
    );
    return true;
  } catch {
    return false;
  }
}
