import { z } from "zod";

import { endpoint } from "./endpoint";

const widget = z.object({
  /** Null until somebody saves the layout. */
  instance_id: z.uuid().nullable(),
  kind: z.string(),
  size: z.enum(["s", "m", "l"]),
});

const layout = z.object({
  template: z.string().nullable(),
  revision: z.number().int().nonnegative(),
  widgets: z.array(widget),
});

export type SpaceLayoutAnswer = z.output<typeof layout>;
export type SpaceLayoutWidget = z.output<typeof widget>;

const scope = z.object({ namespace: z.string(), space: z.string() });

export const getSpaceLayout = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/layout",
  input: scope,
  answer: layout,
  surface: "overview",
  caller: "web_session",
});

export const changeSpaceLayout = endpoint({
  method: "PATCH",
  path: "/v1/namespaces/{namespace}/spaces/{space}/layout",
  input: scope.extend({
    revision: z.number().int().nonnegative(),
    template: z.string().optional(),
    widgets: z.array(
      z.strictObject({
        instance_id: z.uuid().optional(),
        kind: z.string(),
        size: widget.shape.size,
      }),
    ),
  }),
  answer: layout.extend({ outcome: z.literal("done") }),
  surface: "overview",
  caller: "web_session",
});
