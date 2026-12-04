import { z } from "zod";

/** The page's namespace, optional space and live view, and its ordered switcher. */
export type LiveScope = {
  namespace: string;
  space?: string;
  liveView?: string;
  switcher: readonly string[];
};

export const liveSlug = z
  .string()
  .regex(/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/u);

const liveKey = z.string().regex(/^[GT]-[1-9][0-9]*$/u);

export const liveScope = z
  .object({
    namespace: liveSlug,
    space: liveSlug.optional(),
    live_view: liveKey.optional(),
    switcher: z
      .string()
      .optional()
      .transform((value) => (value === undefined ? [] : value.split(",")))
      .pipe(z.array(z.uuid()).max(100)),
  })
  .refine(
    ({ space, live_view }) => live_view === undefined || space !== undefined,
  )
  .transform(({ namespace, space, live_view, switcher }): LiveScope => ({
    namespace,
    space,
    liveView: live_view,
    switcher,
  }));

/** Returns the package-relative stream address for the browser. */
export function liveStreamAddress(scope: LiveScope): string {
  const query = new URLSearchParams({ namespace: scope.namespace });
  if (scope.space !== undefined) query.set("space", scope.space);
  if (scope.liveView !== undefined) query.set("live_view", scope.liveView);
  if (scope.switcher.length) query.set("switcher", scope.switcher.join(","));
  return `/web/live?${query}`;
}
