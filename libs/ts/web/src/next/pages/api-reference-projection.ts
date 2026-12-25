import type { OpenApiDocument } from "../../api/openapi";
import type {
  ApiMethod,
  ApiReferenceAnswer,
  ApiReferenceDocument,
  ApiReferenceField,
  ApiReferenceGroup,
  ApiReferenceOperation,
  ApiReferenceParameter,
  ApiReferencePayload,
  ApiReferenceProblem,
} from "../../shell/api-reference/api-reference-model";

const methods = ["get", "post", "patch", "put", "delete"] as const;
const problemCodePattern = /\b[a-z][a-z0-9_]*\.[a-z][a-z0-9_.]*\b/gu;

type JsonRecord = Record<string, unknown>;

function isRecord(value: unknown): value is JsonRecord {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function asString(value: unknown): string | undefined {
  return typeof value === "string" && value.trim() ? value : undefined;
}

function compareText(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

function resolveRef(
  value: unknown,
  document: OpenApiDocument,
  seen: Set<string>,
): unknown {
  if (!isRecord(value)) return value;
  const ref = asString(value.$ref);
  if (!ref || !ref.startsWith("#/") || seen.has(ref)) return value;
  const parts = ref.slice(2).split("/");
  let current: unknown = document;
  for (const part of parts) {
    const key = part.replace(/~1/gu, "/").replace(/~0/gu, "~");
    if (!isRecord(current) || !Object.hasOwn(current, key)) return value;
    current = current[key];
  }
  seen.add(ref);
  return resolveRef(current, document, seen);
}

function refName(value: unknown): string | undefined {
  if (!isRecord(value)) return undefined;
  const ref = asString(value.$ref);
  if (!ref?.startsWith("#/components/schemas/")) return undefined;
  return ref.slice("#/components/schemas/".length);
}

function schemaType(
  raw: unknown,
  document: OpenApiDocument,
  seen = new Set<string>(),
): string {
  const named = refName(raw);
  const schema = resolveRef(raw, document, seen);
  if (!isRecord(schema)) return "any";
  if (Array.isArray(schema.enum) && schema.enum.length > 0) {
    const shown = schema.enum
      .slice(0, 4)
      .map((item) => JSON.stringify(item))
      .join(" | ");
    return schema.enum.length > 4 ? `${shown} | …` : shown;
  }
  const variants = Array.isArray(schema.oneOf)
    ? schema.oneOf
    : Array.isArray(schema.anyOf)
      ? schema.anyOf
      : undefined;
  if (variants?.length) {
    const labels = [
      ...new Set(
        variants.map((item) => schemaType(item, document, new Set(seen))),
      ),
    ];
    return labels.slice(0, 3).join(" | ") + (labels.length > 3 ? " | …" : "");
  }
  if (Array.isArray(schema.allOf) && schema.allOf.length > 0) {
    const first: unknown = schema.allOf.find(
      (item) => refName(item) !== undefined,
    );
    if (first) return schemaType(first, document, new Set(seen));
  }
  const rawType = schema.type;
  if (Array.isArray(rawType)) {
    return rawType
      .filter((item): item is string => typeof item === "string")
      .join(" | ");
  }
  if (rawType === "array") {
    return `array<${schemaType(schema.items, document, new Set(seen))}>`;
  }
  if (typeof rawType === "string") {
    const format = asString(schema.format);
    if (named && rawType === "object") return named;
    if (format && rawType === "string") return `${rawType} (${format})`;
    return schema.nullable === true ? `${rawType} | null` : rawType;
  }
  if (named) return named;
  if (isRecord(schema.properties)) return "object";
  return "any";
}

function collectObjectFields(
  raw: unknown,
  document: OpenApiDocument,
  seen = new Set<string>(),
): ApiReferenceField[] {
  const schema = resolveRef(raw, document, seen);
  if (!isRecord(schema)) return [];
  const fields = new Map<string, ApiReferenceField>();
  const addFrom = (part: unknown, branchSeen: Set<string>) => {
    const resolved = resolveRef(part, document, branchSeen);
    if (!isRecord(resolved)) return;
    if (Array.isArray(resolved.allOf)) {
      for (const item of resolved.allOf) addFrom(item, new Set(branchSeen));
    }
    const properties = isRecord(resolved.properties)
      ? resolved.properties
      : undefined;
    if (!properties) return;
    const required = new Set(
      Array.isArray(resolved.required)
        ? resolved.required.filter(
            (name): name is string => typeof name === "string",
          )
        : [],
    );
    for (const [name, prop] of Object.entries(properties)) {
      const propResolved = resolveRef(prop, document, new Set(branchSeen));
      fields.set(name, {
        name,
        type: schemaType(prop, document, new Set(branchSeen)),
        required: required.has(name),
        description: isRecord(propResolved)
          ? asString(propResolved.description)
          : undefined,
      });
    }
  };
  addFrom(schema, new Set(seen));
  return [...fields.values()];
}

function readParameters(
  rawList: unknown,
  document: OpenApiDocument,
): ApiReferenceParameter[] {
  if (!Array.isArray(rawList)) return [];
  const out: ApiReferenceParameter[] = [];
  for (const raw of rawList) {
    const param = resolveRef(raw, document, new Set());
    if (!isRecord(param)) continue;
    const name = asString(param.name);
    const location = asString(param.in);
    if (!name || !location) continue;
    out.push({
      name,
      location,
      required: param.required === true || location === "path",
      type: schemaType(param.schema, document),
      description: asString(param.description),
    });
  }
  return out;
}

function readPayload(
  raw: unknown,
  document: OpenApiDocument,
): ApiReferencePayload | undefined {
  const body = resolveRef(raw, document, new Set());
  if (!isRecord(body) || !isRecord(body.content)) return undefined;
  const entry =
    (isRecord(body.content["application/json"])
      ? (["application/json", body.content["application/json"]] as const)
      : undefined) ??
    Object.entries(body.content).find(([, value]) => isRecord(value));
  if (!entry || !isRecord(entry[1])) return undefined;
  const schema = entry[1].schema;
  return {
    contentType: entry[0],
    required: body.required === true,
    schemaSummary: schemaType(schema, document),
    fields: collectObjectFields(schema, document),
  };
}

function extractProblemCodes(description: string | undefined): string[] {
  if (!description) return [];
  const matches = description.match(problemCodePattern) ?? [];
  return [...new Set(matches)];
}

function readResponses(raw: unknown, document: OpenApiDocument) {
  const answers: ApiReferenceAnswer[] = [];
  const problems: ApiReferenceProblem[] = [];
  if (!isRecord(raw)) return { answers, problems };

  for (const [status, entry] of Object.entries(raw).sort(([a], [b]) =>
    compareText(a, b),
  )) {
    const response = resolveRef(entry, document, new Set());
    if (!isRecord(response)) continue;
    const description = asString(response.description);
    const content = isRecord(response.content) ? response.content : undefined;
    const isProblem =
      /^[45]\d\d$/u.test(status) ||
      Boolean(content && Object.hasOwn(content, "application/problem+json"));

    if (isProblem) {
      problems.push({
        status,
        codes: extractProblemCodes(description),
        description,
      });
      continue;
    }

    const mediaEntry =
      (content && isRecord(content["application/json"])
        ? (["application/json", content["application/json"]] as const)
        : undefined) ??
      (content
        ? Object.entries(content).find(([, value]) => isRecord(value))
        : undefined);
    const schema =
      mediaEntry && isRecord(mediaEntry[1]) ? mediaEntry[1].schema : undefined;
    answers.push({
      status,
      description,
      contentType: mediaEntry?.[0],
      schemaSummary:
        schema !== undefined ? schemaType(schema, document) : undefined,
      fields: schema !== undefined ? collectObjectFields(schema, document) : [],
    });
  }

  return { answers, problems };
}

function humanizeSegment(segment: string): string {
  const clean = segment.replace(/[-_]+/gu, " ").replace(/\.json$/u, "");
  return clean.charAt(0).toUpperCase() + clean.slice(1);
}

function groupForOperation(path: string, operation: JsonRecord): string {
  const tags = Array.isArray(operation.tags) ? operation.tags : undefined;
  const tag = tags?.find((item): item is string => typeof item === "string");
  if (tag) return humanizeSegment(tag);

  const trimmed = path.replace(/^\/v\d+\//u, "");
  const parts = trimmed
    .split("/")
    .filter((part) => part && !part.startsWith("{"));
  if (parts[0] === "discovery" || parts[0] === "openapi.json")
    return "Discovery";
  if (parts[0] === "me") return "Me";
  if (parts[0] === "namespaces") {
    if (parts[1] === "spaces" && parts[2]) return humanizeSegment(parts[2]);
    if (parts[1]) return humanizeSegment(parts[1]);
    return "Namespaces";
  }
  return parts[0] ? humanizeSegment(parts[0]) : "General";
}

function slugify(value: string): string {
  return value
    .toLowerCase()
    .replace(/[^a-z0-9]+/gu, "-")
    .replace(/^-|-$/gu, "");
}

function summaryForOperation(
  method: ApiMethod,
  path: string,
  operation: JsonRecord,
): string {
  const summary = asString(operation.summary);
  if (summary) return summary;
  const description = asString(operation.description);
  if (description) return description.split(/\r?\n/u)[0] ?? description;
  const opId = asString(operation.operationId);
  if (opId) return humanizeSegment(opId);
  return `${method} ${path}`;
}

function requiresAuth(operation: JsonRecord): "none" | "bearer" {
  const security = operation.security;
  if (
    Array.isArray(security) &&
    security.some((item) => isRecord(item) && Object.keys(item).length === 0)
  ) {
    return "none";
  }
  return "bearer";
}

export function projectOpenApiDocument(
  document: OpenApiDocument,
): ApiReferenceDocument {
  const grouped = new Map<string, ApiReferenceOperation[]>();
  const pathEntries = Object.entries(document.paths).sort(([a], [b]) =>
    compareText(a, b),
  );

  for (const [path, pathItem] of pathEntries) {
    const sharedParams = readParameters(pathItem.parameters, document);
    for (const methodKey of methods) {
      const rawOperation = pathItem[methodKey];
      if (!isRecord(rawOperation)) continue;
      const method = methodKey.toUpperCase() as ApiMethod;
      const ownParams = readParameters(rawOperation.parameters, document);
      const paramMap = new Map<string, ApiReferenceParameter>();
      for (const param of [...sharedParams, ...ownParams]) {
        paramMap.set(`${param.location}:${param.name}`, param);
      }
      const { answers, problems } = readResponses(
        rawOperation.responses,
        document,
      );
      const groupLabel = groupForOperation(path, rawOperation);
      const operation: ApiReferenceOperation = {
        id: slugify(`${method}-${path}`),
        method,
        path,
        summary: summaryForOperation(method, path, rawOperation),
        description: asString(rawOperation.description),
        operationId: asString(rawOperation.operationId),
        auth: requiresAuth(rawOperation),
        parameters: [...paramMap.values()],
        requestBody: readPayload(rawOperation.requestBody, document),
        answers,
        problems,
      };
      const existing = grouped.get(groupLabel);
      if (existing) existing.push(operation);
      else grouped.set(groupLabel, [operation]);
    }
  }

  const groups: ApiReferenceGroup[] = [...grouped]
    .sort(([a], [b]) => compareText(a, b))
    .map(([label, operations]) => ({
      id: `group-${slugify(label)}`,
      label,
      operations,
    }));

  return {
    title: document.info.title,
    version: document.info.version,
    description: asString(document.info.description),
    groups,
  };
}
