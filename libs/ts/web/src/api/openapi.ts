import { z } from "zod";

import type { Endpoint } from "./endpoint";

export const openApiDocumentSchema = z.looseObject({
  openapi: z.string(),
  info: z.looseObject({
    title: z.string(),
    version: z.string(),
    description: z.string().optional(),
  }),
  servers: z
    .array(
      z.looseObject({
        url: z.string(),
        description: z.string().optional(),
      }),
    )
    .optional(),
  security: z.array(z.record(z.string(), z.unknown())).optional(),
  paths: z.record(z.string(), z.record(z.string(), z.unknown())).default({}),
  components: z
    .looseObject({
      schemas: z.record(z.string(), z.unknown()).optional(),
      parameters: z.record(z.string(), z.unknown()).optional(),
      responses: z.record(z.string(), z.unknown()).optional(),
    })
    .optional(),
});

export type OpenApiDocument = z.output<typeof openApiDocumentSchema>;

export const getOpenApi = {
  method: "GET",
  path: "/v1/openapi.json",
  input: z.object({}),
  answer: openApiDocumentSchema,
  surface: "api_reference",
  caller: "none",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
