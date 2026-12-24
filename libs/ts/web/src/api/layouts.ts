import { z } from "zod";

import { endpoint } from "./endpoint";

export const getSpaceLayout = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/layout",
  input: z.object({ namespace: z.string(), space: z.string() }),
  answer: z.object({
    widgets: z.array(
      z.object({ kind: z.string(), size: z.enum(["s", "m", "l"]) }),
    ),
  }),
  surface: "overview",
  caller: "web_session",
});
