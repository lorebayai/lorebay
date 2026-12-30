import { z } from "zod";

import { endpoint } from "./endpoint";

export const liveViewChoice = z.object({
  view: z.enum(["canvas", "outline"]),
  twin_order: z.enum(["newest", "oldest"]),
  zoom: z.enum(["overview", "chapters", "detail"]),
});

export type LiveViewChoice = z.output<typeof liveViewChoice>;

export const DEFAULT_LIVE_VIEW_CHOICE: LiveViewChoice = {
  view: "outline",
  twin_order: "newest",
  zoom: "chapters",
};

const namespace = z.object({ namespace: z.string() });

export const getLiveViewChoice = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/views/live_view",
  input: namespace,
  answer: liveViewChoice,
  surface: "live_view",
  caller: "web_session",
});

export const changeLiveViewChoice = endpoint({
  method: "PATCH",
  path: "/v1/namespaces/{namespace}/views/live_view",
  input: namespace.extend(liveViewChoice.partial().shape),
  answer: liveViewChoice.extend({ outcome: z.string() }),
  surface: "live_view",
  caller: "web_session",
});
