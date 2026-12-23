import { z } from "zod";

import { liveSlug } from "../live/scope";
import { endpoint } from "./endpoint";

export const homeWidgetSize = z.enum(["s", "m", "l"]);
const filters = z.record(z.string(), z.array(z.string()));

const homeWidget = z.object({
  id: z.uuid(),
  kind: z.string(),
  size: homeWidgetSize,
  from_space: z.uuid().nullable(),
  filters,
});

const homePin = z.object({
  id: z.uuid(),
  object: z.object({ kind: z.string(), id: z.uuid() }),
});

const homeTemplate = z.object({
  key: z.string(),
  name: z.string(),
  job: z.string(),
  widgets: z.array(z.object({ kind: z.string(), size: homeWidgetSize })),
});

export const homeLayout = z.object({
  revision: z.number().int().nonnegative(),
  template: z.string(),
  widgets: z.array(homeWidget),
  pins: z.array(homePin),
});

export const home = z.object({
  layout: homeLayout.nullable(),
  setup_line: z.boolean(),
  suggestion: z.string().nullable(),
  gallery_suggestions: z.array(z.string()),
  templates: z.array(homeTemplate),
});

export type Home = z.output<typeof home>;
export type HomeLayoutAnswer = z.output<typeof homeLayout>;
export type HomeWidgetAnswer = z.output<typeof homeWidget>;

const written = home.extend({ outcome: z.string() });
const namespace = z.object({ namespace: liveSlug });

export const savedWidget = z.object({
  id: z.uuid().optional(),
  kind: z.string().optional(),
  size: homeWidgetSize,
  from_space: z.string().nullable().optional(),
  filters,
});

export const getHomeLayout = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/home/layout",
  input: namespace,
  answer: home,
  surface: "home",
  caller: "web_session",
});

export const createHomeLayout = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/home/layout",
  input: namespace,
  answer: written,
  surface: "home",
  caller: "web_session",
});

const change = {
  method: "PATCH",
  path: "/v1/namespaces/{namespace}/home/layout",
  answer: written,
  surface: "home",
  caller: "web_session",
} as const;

export const saveHomeLayout = endpoint({
  ...change,
  input: namespace.extend({
    revision: z.number().int().nonnegative(),
    widgets: z.array(savedWidget),
    pins: z.array(z.uuid()),
    template: z.string().optional(),
  }),
});

export const addHomeWidget = endpoint({
  ...change,
  input: namespace.extend({
    add: z.object({
      kind: z.string(),
      size: homeWidgetSize,
      from_space: z.string().nullable().optional(),
      filters,
    }),
  }),
});

export const removeHomeWidget = endpoint({
  ...change,
  input: namespace.extend({ remove: z.uuid() }),
});

export const changeHomeTemplate = endpoint({
  method: "PATCH",
  path: "/v1/namespaces/{namespace}/home/template",
  input: namespace.extend({ template: z.string() }),
  answer: written,
  surface: "home",
  caller: "web_session",
});

export const restoreHomeLayout = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/home/layout/restore",
  input: namespace,
  answer: written,
  surface: "home",
  caller: "web_session",
});

export const homeOpenKinds = [
  "request",
  "goal",
  "task",
  "entry",
  "file",
  "live_view",
  "agent",
  "space",
] as const;

export const addHomeOpen = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/home/opens",
  input: namespace.extend({ kind: z.enum(homeOpenKinds) }),
  answer: z.object({ outcome: z.string() }),
  surface: "home",
  caller: "web_session",
});

export const hideHomeSuggestion = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/home/suggestions/{suggestion}/hide",
  input: namespace.extend({ suggestion: z.string() }),
  answer: z.object({ outcome: z.string() }),
  surface: "home",
  caller: "web_session",
});
