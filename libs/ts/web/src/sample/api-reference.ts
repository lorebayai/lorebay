import type { OpenApiDocument } from "../api/openapi";
import type { ApiReferenceDocument } from "../shell/api-reference/api-reference-model";

export const sampleApiBase = "https://api.lorebay.example.com";

export const sampleOpenApiDocument: OpenApiDocument = {
  openapi: "3.1.0",
  info: {
    title: "lorebay-server",
    version: "1.0.0",
    description:
      "An unsupported method on a recognized path returns 405 `validation.method_not_allowed`. An unknown path normally returns 404 `not_found.generic`.\n\nWrite requests accept optional `Idempotency-Key` (a UUIDv7).",
  },
  paths: {
    "/v1/discovery": {
      get: {
        operationId: "get_discovery",
        summary: "Read public server capabilities and base addresses.",
        security: [],
        responses: {
          "200": {
            description: "Public discovery document",
            content: {
              "application/json": {
                schema: { $ref: "#/components/schemas/DiscoveryResponse" },
              },
            },
          },
          "500": {
            description: "server.internal",
            content: { "application/problem+json": {} },
          },
        },
      },
    },
    "/v1/openapi.json": {
      get: {
        operationId: "get_openapi",
        summary: "The Public listener's versioned API reference.",
        security: [],
        responses: {
          "200": {
            description: "OpenAPI document",
            content: { "application/json": { schema: { type: "object" } } },
          },
          "501": {
            description: "server.feature_unsupported",
            content: { "application/problem+json": {} },
          },
        },
      },
    },
    "/v1/namespaces": {
      get: {
        operationId: "list_namespaces",
        summary: "List namespaces the caller can open.",
        parameters: [
          {
            name: "limit",
            in: "query",
            description: "Maximum number of namespaces per page.",
            schema: { type: "integer" },
          },
          {
            name: "cursor",
            in: "query",
            description: "Opaque cursor returned by the previous page.",
            schema: { type: "string" },
          },
        ],
        responses: {
          "200": {
            description: "A page of namespaces",
            content: {
              "application/json": {
                schema: { $ref: "#/components/schemas/NamespaceListResponse" },
              },
            },
          },
          "401": {
            description: "auth.unauthorized; session.ended",
            content: { "application/problem+json": {} },
          },
          "503": {
            description: "server.timeout",
            content: { "application/problem+json": {} },
          },
        },
      },
    },
    "/v1/namespaces/{namespace}/spaces": {
      post: {
        operationId: "create_space",
        summary: "Create a space in a namespace.",
        parameters: [
          {
            name: "namespace",
            in: "path",
            required: true,
            description: "The namespace's slug or ID.",
            schema: { type: "string" },
          },
        ],
        requestBody: {
          required: true,
          content: {
            "application/json": {
              schema: {
                type: "object",
                required: ["name", "slug"],
                properties: {
                  name: {
                    type: "string",
                    description: "Display name for the space.",
                  },
                  slug: {
                    type: "string",
                    description: "URL-safe identifier within the namespace.",
                  },
                  visibility: {
                    type: "string",
                    enum: ["open", "private"],
                    description: "Who in the organization can join.",
                  },
                },
              },
            },
          },
        },
        responses: {
          "201": {
            description: "Created space",
            content: {
              "application/json": {
                schema: { $ref: "#/components/schemas/SpaceResponse" },
              },
            },
          },
          "401": {
            description: "auth.unauthorized; session.ended",
            content: { "application/problem+json": {} },
          },
          "409": {
            description: "space.slug_taken",
            content: { "application/problem+json": {} },
          },
          "422": {
            description: "validation.failed",
            content: { "application/problem+json": {} },
          },
        },
      },
    },
  },
  components: {
    schemas: {
      DiscoveryResponse: {
        type: "object",
        required: ["edition", "surfaces"],
        properties: {
          edition: { type: "string", description: "Server edition label." },
          surfaces: {
            type: "array",
            items: { type: "string" },
            description: "Released surface names.",
          },
        },
      },
      NamespaceListResponse: {
        type: "object",
        required: ["items", "next_cursor"],
        properties: {
          items: {
            type: "array",
            items: { $ref: "#/components/schemas/NamespaceResponse" },
          },
          next_cursor: { type: "string", nullable: true },
        },
      },
      NamespaceResponse: {
        type: "object",
        required: ["id", "slug", "name", "kind"],
        properties: {
          id: { type: "string", description: "Namespace UUID." },
          slug: { type: "string", description: "Address slug." },
          name: { type: "string", description: "Display name." },
          kind: { type: "string", enum: ["org", "personal"] },
        },
      },
      SpaceResponse: {
        type: "object",
        required: ["id", "slug", "name"],
        properties: {
          id: { type: "string" },
          slug: { type: "string" },
          name: { type: "string" },
        },
      },
    },
  },
};

export const sampleApiReference: ApiReferenceDocument = {
  title: "lorebay-server",
  version: "1.0.0",
  description: sampleOpenApiDocument.info.description,
  groups: [
    {
      id: "group-discovery",
      label: "Discovery",
      operations: [
        {
          id: "get-v1-discovery",
          method: "GET",
          path: "/v1/discovery",
          summary: "Read public server capabilities and base addresses.",
          operationId: "get_discovery",
          auth: "none",
          parameters: [],
          answers: [
            {
              status: "200",
              description: "Public discovery document",
              contentType: "application/json",
              schemaSummary: "DiscoveryResponse",
              fields: [
                {
                  name: "edition",
                  type: "string",
                  required: true,
                  description: "Server edition label.",
                },
                {
                  name: "surfaces",
                  type: "array<string>",
                  required: true,
                  description: "Released surface names.",
                },
              ],
            },
          ],
          problems: [{ status: "500", codes: ["server.internal"] }],
        },
        {
          id: "get-v1-openapi-json",
          method: "GET",
          path: "/v1/openapi.json",
          summary: "The Public listener's versioned API reference.",
          operationId: "get_openapi",
          auth: "none",
          parameters: [],
          answers: [
            {
              status: "200",
              description: "OpenAPI document",
              contentType: "application/json",
              schemaSummary: "object",
              fields: [],
            },
          ],
          problems: [{ status: "501", codes: ["server.feature_unsupported"] }],
        },
      ],
    },
    {
      id: "group-namespaces",
      label: "Namespaces",
      operations: [
        {
          id: "get-v1-namespaces",
          method: "GET",
          path: "/v1/namespaces",
          summary: "List namespaces the caller can open.",
          operationId: "list_namespaces",
          auth: "bearer",
          parameters: [
            {
              name: "limit",
              location: "query",
              required: false,
              type: "integer",
              description: "Maximum number of namespaces per page.",
            },
            {
              name: "cursor",
              location: "query",
              required: false,
              type: "string",
              description: "Opaque cursor returned by the previous page.",
            },
          ],
          answers: [
            {
              status: "200",
              description: "A page of namespaces",
              contentType: "application/json",
              schemaSummary: "NamespaceListResponse",
              fields: [
                {
                  name: "items",
                  type: "array<NamespaceResponse>",
                  required: true,
                },
                { name: "next_cursor", type: "string | null", required: true },
              ],
            },
          ],
          problems: [
            { status: "401", codes: ["auth.unauthorized", "session.ended"] },
            { status: "503", codes: ["server.timeout"] },
          ],
        },
      ],
    },
    {
      id: "group-spaces",
      label: "Spaces",
      operations: [
        {
          id: "post-v1-namespaces-namespace-spaces",
          method: "POST",
          path: "/v1/namespaces/{namespace}/spaces",
          summary: "Create a space in a namespace.",
          operationId: "create_space",
          auth: "bearer",
          parameters: [
            {
              name: "namespace",
              location: "path",
              required: true,
              type: "string",
              description: "The namespace's slug or ID.",
            },
          ],
          requestBody: {
            contentType: "application/json",
            required: true,
            schemaSummary: "object",
            fields: [
              {
                name: "name",
                type: "string",
                required: true,
                description: "Display name for the space.",
              },
              {
                name: "slug",
                type: "string",
                required: true,
                description: "URL-safe identifier within the namespace.",
              },
              {
                name: "visibility",
                type: '"open" | "private"',
                required: false,
                description: "Who in the organization can join.",
              },
            ],
          },
          answers: [
            {
              status: "201",
              description: "Created space",
              contentType: "application/json",
              schemaSummary: "SpaceResponse",
              fields: [
                { name: "id", type: "string", required: true },
                { name: "slug", type: "string", required: true },
                { name: "name", type: "string", required: true },
              ],
            },
          ],
          problems: [
            { status: "401", codes: ["auth.unauthorized", "session.ended"] },
            { status: "409", codes: ["space.slug_taken"] },
            { status: "422", codes: ["validation.failed"] },
          ],
        },
      ],
    },
  ],
};

export const emptyApiReference: ApiReferenceDocument = {
  title: "lorebay-server",
  version: "1.0.0",
  groups: [],
};
