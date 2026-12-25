import { z } from "zod";

import { endpoint } from "./endpoint";

const spacePin = z.object({
  place: z.number().int().positive(),
  target: z.object({
    kind: z.string(),
    id: z.string(),
    key: z.string(),
    path: z.string().nullable(),
    name: z.string(),
  }),
  version: z.object({ number: z.number().int().positive() }).nullable(),
  /** The newest version above the pinned one. */
  newer: z.number().int().positive().nullable(),
  pinned_by: z.object({ id: z.string(), name: z.string() }),
});

export type SpacePin = z.output<typeof spacePin>;

export const listSpacePins = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/pins",
  input: z.object({
    namespace: z.string(),
    space: z.string(),
    kind: z.enum(["entry", "file", "goal", "link", "live_view"]).optional(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    items: z.array(spacePin),
    next_cursor: z.string().nullable(),
  }),
  surface: "pins",
  caller: "web_session",
});

export const removeSpacePin = endpoint({
  method: "DELETE",
  path: "/v1/namespaces/{namespace}/spaces/{space}/pins/{record}",
  input: z.object({
    namespace: z.string(),
    space: z.string(),
    /** The pinned target's ID. */
    record: z.string(),
  }),
  answer: z.object({ outcome: z.literal("done") }),
  surface: "pins",
  caller: "web_session",
});

/** Pins at the end of the space's pins, and leaves a pin already there where it is. */
export const addSpacePin = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/pins",
  input: z.object({
    namespace: z.string(),
    space: z.string(),
    /** The target's ID, or a live view's path. */
    target: z.string(),
    /** A file's version; the newest when absent. */
    version: z.number().int().positive().optional(),
  }),
  answer: removeSpacePin.answer,
  surface: "pins",
  caller: "web_session",
});

export const moveSpacePin = endpoint({
  method: "POST",
  path: "/v1/namespaces/{namespace}/spaces/{space}/pins/{record}/move",
  input: z.object({
    namespace: z.string(),
    space: z.string(),
    /** The pinned target's ID. */
    record: z.string(),
    /** Counts from 1 among the pins the caller can see. */
    place: z.number().int().positive(),
  }),
  answer: removeSpacePin.answer,
  surface: "pins",
  caller: "web_session",
});
