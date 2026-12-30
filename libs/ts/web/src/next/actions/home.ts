"use server";

import { z } from "zod";

import {
  changeHomeTemplate,
  createHomeLayout,
  getHomeLayout,
  hideHomeSuggestion,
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
  template: z.string().optional(),
});
const templateSchema = scope.extend({ template: z.string() });
const addSpaceWidgetSchema = scope.extend({
  kind: z.enum(["latest_results", "since_you_looked", "feed"]),
  from_space: z.uuid(),
});

/** Revision-checked space-copy append: skips if the same (kind, from_space) already exists, rechecks once on conflict. */
export async function addSpaceWidgetToHomeAction(
  input: z.input<typeof addSpaceWidgetSchema>,
): Promise<HomeWriteResult & { alreadyExists?: boolean }> {
  const checked = addSpaceWidgetSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "failed" };
  const { namespace, kind, from_space } = checked.data;
  await requireViewer(await requestAddress());
  if (!isReleased("home", await readReleasedSurfaces()))
    return { ok: false, code: "failed" };
  for (let attempt = 0; attempt < 2; attempt += 1) {
    let current: Home;
    try {
      current = await call(getHomeLayout, { namespace });
    } catch {
      return { ok: false, code: "failed" };
    }
    let existing = current.layout;
    if (!existing) {
      try {
        current = await call(createHomeLayout, { namespace }, key());
      } catch {
        return { ok: false, code: "failed" };
      }
      existing = current.layout;
    }
    if (!existing) return { ok: false, code: "failed" };
    if (
      existing.widgets.some(
        (widget) => widget.kind === kind && widget.from_space === from_space,
      )
    ) {
      return { ok: true, alreadyExists: true, home: current };
    }
    const saved = await write(namespace, () =>
      call(
        saveHomeLayout,
        {
          namespace,
          revision: existing.revision,
          widgets: [
            ...existing.widgets.map((widget) => ({
              id: widget.id,
              size: widget.size,
              from_space: widget.from_space,
              filters: widget.filters,
            })),
            { kind, size: "m" as const, from_space, filters: {} },
          ],
          pins: existing.pins.map((pin) => pin.id),
        },
        key(),
      ),
    );
    if (saved.ok || saved.code !== "changed") return saved;
  }
  return { ok: false, code: "failed" };
}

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

export async function changeHomeTemplateAction(
  input: z.input<typeof templateSchema>,
): Promise<HomeWriteResult> {
  const checked = templateSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "failed" };
  return write(checked.data.namespace, () =>
    call(changeHomeTemplate, checked.data, key()),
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
