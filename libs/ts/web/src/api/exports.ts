import { z } from "zod";

import { endpoint } from "./endpoint";

export const getExportContent = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/exports/{export}/content",
  input: z.object({ namespace: z.string(), export: z.string() }),
  answer: z.never(),
  surface: "web_api",
  caller: "web_session",
});
