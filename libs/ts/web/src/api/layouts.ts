import { z } from "zod";

import { endpoint } from "./endpoint";

const widget = z.object({
  /** Null until somebody saves the layout. */
  instance_id: z.uuid().nullable(),
  kind: z.string(),
  size: z.enum(["s", "m", "l"]),
});

const setupCard = z.object({
  hidden: z.boolean(),
  dismissed: z
    .object({
      by: z.object({ id: z.uuid(), name: z.string() }),
      at: z.string(),
    })
    .nullable(),
  /** The reader's own agent; not read once the card is hidden or dismissed. */
  agent: z
    .object({ id: z.uuid(), name: z.string(), here: z.boolean() })
    .nullable(),
});

const layout = z.object({
  template: z.string().nullable(),
  revision: z.number().int().nonnegative(),
  widgets: z.array(widget),
  /** The reader's Get started card; null where they have none. */
  setup_card: setupCard.nullable(),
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

export const hideSetupCard = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/setup-card/hide",
  input: scope.extend({
    /** Removes it from everyone's Overview, not only the reader's. */
    for_everyone: z.boolean(),
    /** False takes it back. */
    hidden: z.boolean(),
  }),
  answer: z.object({
    outcome: z.literal("done"),
    setup_card: layout.shape.setup_card,
  }),
  surface: "overview",
  caller: "web_session",
});
