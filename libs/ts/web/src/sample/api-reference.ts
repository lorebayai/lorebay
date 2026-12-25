import type { OpenApiDocument } from "../api/openapi";
import type { ApiReferenceDocument } from "../shell/api-reference/api-reference-model";
import { projectOpenApiDocument } from "../shell/api-reference/api-reference-projection";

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
        tags: ["crate::discovery::get_discovery"],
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
    "/v1/me/notification-settings": {
      patch: {
        operationId: "change_notification_settings",
        summary: "Change notification email settings.",
        security: [{}, { bearer: [] }],
        requestBody: {
          required: true,
          description:
            "Send signed settings fields with a bearer token, or send only `unsubscribe_token` without Authorization.",
          content: {
            "application/json": {
              schema: {
                oneOf: [
                  { $ref: "#/components/schemas/SignedSettingsBody" },
                  { $ref: "#/components/schemas/UnsubscribeBody" },
                ],
              },
            },
          },
        },
        responses: {
          "200": {
            description: "Updated settings",
            content: {
              "application/json": {
                schema: { type: "object" },
              },
            },
          },
          "403": {
            description: "caller.person_only; a refusal's own code, for a rule",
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
            description:
              "Maximum number of namespaces per page; defaults to `50`.",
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
        tags: ["crate::spaces::create"],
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
      SignedSettingsBody: {
        type: "object",
        properties: {
          waiting_on_you: {
            type: "string",
            enum: ["on", "off"],
            description: "Whether waiting-on-you emails are sent.",
          },
        },
      },
      UnsubscribeBody: {
        type: "object",
        required: ["unsubscribe_token"],
        properties: {
          unsubscribe_token: {
            type: "string",
            description: "Signed one-click token from an email link.",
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

export const sampleApiReference: ApiReferenceDocument = projectOpenApiDocument(
  sampleOpenApiDocument,
);

const longPathsOpenApiDocument: OpenApiDocument = {
  openapi: "3.1.0",
  info: {
    title: "lorebay-server",
    version: "1.0.0",
    description: "Namespace agent routes sharing a long path prefix.",
  },
  paths: {
    "/v1/namespaces/{namespace}/agents": {
      get: {
        operationId: "list_agents",
        summary: "List agents in a namespace.",
        responses: { "200": { description: "A page of agents" } },
      },
    },
    "/v1/namespaces/{namespace}/agents/{agent}": {
      get: {
        operationId: "get_agent",
        summary: "Read one agent.",
        responses: { "200": { description: "Agent details" } },
      },
    },
    "/v1/namespaces/{namespace}/agents/{agent}/arrivals": {
      get: {
        operationId: "list_agent_arrivals",
        summary: "Read an agent's arrivals.",
        responses: { "200": { description: "Agent arrivals" } },
      },
    },
    "/v1/namespaces/{namespace}/agents/{agent}/decline": {
      post: {
        operationId: "decline_agent",
        summary: "Decline a pending agent request.",
        responses: { "200": { description: "Request declined" } },
      },
    },
    "/v1/namespaces/{namespace}/agents/{agent}/disconnect": {
      post: {
        operationId: "disconnect_agent",
        summary: "Disconnect an agent from the namespace.",
        responses: { "200": { description: "Agent disconnected" } },
      },
    },
    "/v1/namespaces/{namespace}/agents/{agent}/ok": {
      post: {
        operationId: "approve_agent",
        summary: "Approve a pending agent request.",
        responses: { "200": { description: "Request approved" } },
      },
    },
    "/v1/namespaces/{namespace}/agents/{agent}/prompt": {
      get: {
        operationId: "get_agent_prompt",
        summary: "Read an agent's connection prompt.",
        responses: { "200": { description: "Connection prompt" } },
      },
    },
    "/v1/namespaces/{namespace}/agents/{agent}/runs": {
      post: {
        operationId: "add_agent_run",
        summary: "Record an agent run.",
        responses: { "201": { description: "Run created" } },
      },
    },
    "/v1/namespaces/{namespace}/agents/{agent}/session-start": {
      get: {
        operationId: "get_agent_session_start",
        summary: "Read an agent's session start payload.",
        responses: { "200": { description: "Session start payload" } },
      },
    },
    "/v1/namespaces/{namespace}/spaces/{space}/agents/{agent}": {
      delete: {
        operationId: "remove_space_agent",
        summary: "Remove an agent from a space.",
        responses: { "204": { description: "Agent removed" } },
      },
    },
  },
};

export const longPathsApiReference: ApiReferenceDocument =
  projectOpenApiDocument(longPathsOpenApiDocument);

export const emptyApiReference: ApiReferenceDocument = {
  title: "lorebay-server",
  version: "1.0.0",
  groups: [],
  types: [],
};
