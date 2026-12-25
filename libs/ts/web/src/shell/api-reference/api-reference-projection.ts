import type { OpenApiDocument } from "../../api/openapi";
import type {
  ApiAuth,
  ApiReferenceAnswer,
  ApiReferenceDocument,
  ApiReferenceField,
  ApiReferenceGroup,
  ApiReferenceMedia,
  ApiReferenceOperation,
  ApiReferenceParameter,
  ApiReferencePayload,
  ApiReferenceProblem,
  ApiReferenceType,
  ApiReferenceTypeRef,
  ApiReferenceVariant,
} from "./api-reference-model";

const methods = [
  "get",
  "put",
  "post",
  "delete",
  "options",
  "head",
  "patch",
  "trace",
  "query",
] as const;
const problemCodePattern = /\b[a-z][a-z0-9_]*\.[a-z][a-z0-9_.]*\b/gu;
const schemaRefPrefix = "#/components/schemas/";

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

function slugify(value: string): string {
  return value
    .toLowerCase()
    .replace(/[^a-z0-9]+/gu, "-")
    .replace(/^-|-$/gu, "");
}

function typeId(name: string): string {
  return `type-${slugify(name)}`;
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
  const resolved = resolveRef(current, document, seen);
  // OpenAPI 3.1 allows sibling properties alongside $ref.
  if (isRecord(resolved) && Object.keys(value).length > 1) {
    const siblings = Object.fromEntries(
      Object.entries(value).filter(([key]) => key !== "$ref"),
    );
    return { ...resolved, ...siblings };
  }
  return resolved;
}

function schemaRefName(value: unknown): string | undefined {
  if (!isRecord(value)) return undefined;
  const ref = asString(value.$ref);
  if (!ref?.startsWith(schemaRefPrefix)) return undefined;
  return ref.slice(schemaRefPrefix.length);
}

function schemaRefs(
  raw: unknown,
  document: OpenApiDocument,
  referenced: Set<string>,
  seen = new Set<string>(),
): ApiReferenceTypeRef[] {
  const found = new Map<string, ApiReferenceTypeRef>();
  const visit = (node: unknown, branchSeen: Set<string>) => {
    if (!isRecord(node)) return;
    const named = schemaRefName(node);
    if (named) {
      referenced.add(named);
      found.set(named, { name: named, id: typeId(named) });
      const ref = `${schemaRefPrefix}${named}`;
      if (branchSeen.has(ref)) return;
      branchSeen.add(ref);
    }
    const resolved = resolveRef(node, document, new Set(branchSeen));
    if (!isRecord(resolved)) return;
    const isArray =
      resolved.type === "array" ||
      (Array.isArray(resolved.type) && resolved.type.includes("array")) ||
      isRecord(resolved.items);
    if (isArray) {
      visit(resolved.items, new Set(branchSeen));
    }
    if (isRecord(resolved.additionalProperties)) {
      visit(resolved.additionalProperties, new Set(branchSeen));
    }
    for (const key of ["oneOf", "anyOf", "allOf"] as const) {
      const list = resolved[key];
      if (Array.isArray(list)) {
        for (const item of list) visit(item, new Set(branchSeen));
      }
    }
  };
  visit(raw, new Set(seen));
  return [...found.values()];
}

function schemaType(
  raw: unknown,
  document: OpenApiDocument,
  seen = new Set<string>(),
  options?: { fullEnum?: boolean },
): string {
  const named = schemaRefName(raw);
  if (named) return named;
  const schema = resolveRef(raw, document, seen);
  if (!isRecord(schema)) return "any";
  if (Array.isArray(schema.enum) && schema.enum.length > 0) {
    const limit = options?.fullEnum ? schema.enum.length : 4;
    const shown = schema.enum
      .slice(0, limit)
      .map((item) => JSON.stringify(item))
      .join(" | ");
    return schema.enum.length > limit ? `${shown} | …` : shown;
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
    const labels = schema.allOf
      .map((item) => schemaRefName(item))
      .filter((name): name is string => Boolean(name));
    if (labels.length > 0) return labels.join(" & ");
  }
  const rawType = schema.type;
  if (Array.isArray(rawType)) {
    return rawType
      .filter((item): item is string => typeof item === "string")
      .map((item) =>
        item === "array"
          ? `array<${schemaType(schema.items, document, new Set(seen))}>`
          : item,
      )
      .join(" | ");
  }
  if (rawType === "array") {
    return `array<${schemaType(schema.items, document, new Set(seen))}>`;
  }
  if (typeof rawType === "string") {
    const format = asString(schema.format);
    if (format && rawType === "string") return `${rawType} (${format})`;
    return schema.nullable === true ? `${rawType} | null` : rawType;
  }
  if (isRecord(schema.properties)) return "object";
  return "any";
}

function collectObjectFields(
  raw: unknown,
  document: OpenApiDocument,
  referenced: Set<string>,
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
      const typeRefs = schemaRefs(prop, document, referenced, branchSeen);
      fields.set(name, {
        name,
        type: schemaType(prop, document, new Set(branchSeen)),
        typeRefs: typeRefs.length > 0 ? typeRefs : undefined,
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

function collectVariants(
  raw: unknown,
  document: OpenApiDocument,
  referenced: Set<string>,
  seen = new Set<string>(),
): ApiReferenceVariant[] | undefined {
  const schema = resolveRef(raw, document, new Set(seen));
  if (!isRecord(schema)) return undefined;
  const list = Array.isArray(schema.oneOf)
    ? schema.oneOf
    : Array.isArray(schema.anyOf)
      ? schema.anyOf
      : undefined;
  if (!list || list.length === 0) return undefined;
  const variants: ApiReferenceVariant[] = [];
  for (const [index, entry] of list.entries()) {
    const ref = schemaRefName(entry);
    const resolved = resolveRef(entry, document, new Set(seen));
    const type = schemaType(entry, document, new Set(seen));
    const typeRefs = schemaRefs(entry, document, referenced, seen);
    const fields = collectObjectFields(
      entry,
      document,
      referenced,
      new Set(seen),
    );
    const title = isRecord(resolved) ? asString(resolved.title) : undefined;
    const requiredNames =
      isRecord(resolved) && Array.isArray(resolved.required)
        ? resolved.required
            .filter((item): item is string => typeof item === "string")
            .slice(0, 3)
        : [];
    const inlineName =
      type === "object" && requiredNames.length > 0
        ? `object { ${requiredNames.join(", ")} }`
        : `Option ${String(index + 1)}`;
    const name = ref ?? title ?? (type === "object" ? inlineName : type);
    variants.push({
      name,
      type,
      typeRefs: typeRefs.length > 0 ? typeRefs : undefined,
      description: isRecord(resolved)
        ? asString(resolved.description)
        : undefined,
      fields,
    });
  }
  return variants.length > 0 ? variants : undefined;
}

function readParameters(
  rawList: unknown,
  document: OpenApiDocument,
  referenced: Set<string>,
): ApiReferenceParameter[] {
  if (!Array.isArray(rawList)) return [];
  const out: ApiReferenceParameter[] = [];
  for (const raw of rawList) {
    const param = resolveRef(raw, document, new Set());
    if (!isRecord(param)) continue;
    const name = asString(param.name);
    const location = asString(param.in);
    if (!name || !location) continue;
    const typeRefs = schemaRefs(param.schema, document, referenced);
    out.push({
      name,
      location,
      required: param.required === true || location === "path",
      type: schemaType(param.schema, document),
      typeRefs: typeRefs.length > 0 ? typeRefs : undefined,
      description: asString(param.description),
    });
  }
  return out;
}

function orderedMediaEntries(content: JsonRecord): [string, JsonRecord][] {
  const entries = Object.entries(content).filter(
    (entry): entry is [string, JsonRecord] => isRecord(entry[1]),
  );
  return entries.sort(([a], [b]) => {
    if (a === "application/json") return -1;
    if (b === "application/json") return 1;
    return compareText(a, b);
  });
}

function readMediaList(
  content: JsonRecord | undefined,
  document: OpenApiDocument,
  referenced: Set<string>,
): ApiReferenceMedia[] {
  if (!content) return [];
  return orderedMediaEntries(content).map(([contentType, media]) => {
    const schema = media.schema;
    const typeRefs = schemaRefs(schema, document, referenced);
    const fields =
      schema !== undefined
        ? collectObjectFields(schema, document, referenced)
        : [];
    const variants =
      fields.length === 0 && schema !== undefined
        ? collectVariants(schema, document, referenced)
        : undefined;
    return {
      contentType,
      schemaSummary:
        schema !== undefined ? schemaType(schema, document) : "any",
      typeRefs: typeRefs.length > 0 ? typeRefs : undefined,
      fields,
      variants,
    };
  });
}

function readPayload(
  raw: unknown,
  document: OpenApiDocument,
  referenced: Set<string>,
): ApiReferencePayload | undefined {
  const body = resolveRef(raw, document, new Set());
  if (!isRecord(body) || !isRecord(body.content)) return undefined;
  const media = readMediaList(body.content, document, referenced);
  if (media.length === 0) return undefined;
  return {
    required: body.required === true,
    description: asString(body.description),
    media,
  };
}

function extractProblem(description: string | undefined): {
  codes: string[];
  detail?: string;
} {
  if (!description) return { codes: [] };
  const codes = [...new Set(description.match(problemCodePattern) ?? [])];
  if (codes.length === 0) return { codes: [], detail: description };
  const stripped = description
    .replace(problemCodePattern, "")
    .replace(/\b(?:or|and)\b/gu, "")
    .replace(/[;,.]/gu, "")
    .trim();
  return {
    codes,
    detail: stripped ? description : undefined,
  };
}

function readResponses(
  raw: unknown,
  document: OpenApiDocument,
  referenced: Set<string>,
) {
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
      const { codes, detail } = extractProblem(description);
      problems.push({ status, codes, detail, description });
      continue;
    }

    answers.push({
      status,
      description,
      media: readMediaList(content, document, referenced),
    });
  }

  return { answers, problems };
}

function humanizeSegment(segment: string): string {
  const clean = segment.replace(/[-_]+/gu, " ").replace(/\.json$/u, "");
  return clean.charAt(0).toUpperCase() + clean.slice(1);
}

function groupForOperation(path: string): string {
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

function summaryForOperation(
  method: string,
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

function authForOperation(
  operation: JsonRecord,
  document: OpenApiDocument,
): ApiAuth {
  const security = Array.isArray(operation.security)
    ? operation.security
    : Array.isArray(document.security)
      ? document.security
      : undefined;
  if (!security) return "bearer";
  if (security.length === 0) return "none";
  const hasEmpty = security.some(
    (item) => isRecord(item) && Object.keys(item).length === 0,
  );
  const hasScheme = security.some(
    (item) => isRecord(item) && Object.keys(item).length > 0,
  );
  if (hasEmpty && hasScheme) return "optional";
  if (hasEmpty) return "none";
  return "bearer";
}

function collectOperationsFromPathItem(
  pathItem: JsonRecord,
): [string, JsonRecord][] {
  const found: [string, JsonRecord][] = [];
  for (const methodKey of methods) {
    const rawOperation = pathItem[methodKey];
    if (isRecord(rawOperation)) {
      found.push([methodKey.toUpperCase(), rawOperation]);
    }
  }
  const additional = pathItem.additionalOperations;
  if (isRecord(additional)) {
    for (const [methodKey, rawOperation] of Object.entries(additional).sort(
      ([a], [b]) => compareText(a, b),
    )) {
      if (isRecord(rawOperation)) {
        found.push([methodKey.toUpperCase(), rawOperation]);
      }
    }
  }
  return found;
}

function projectReferencedTypes(
  document: OpenApiDocument,
  referenced: Set<string>,
): ApiReferenceType[] {
  const schemas = document.components?.schemas;
  if (!isRecord(schemas)) return [];
  const emitted = new Set<string>();
  const queue = [...referenced];
  const types: ApiReferenceType[] = [];

  while (queue.length > 0) {
    const name = queue.shift();
    if (!name || emitted.has(name) || !Object.hasOwn(schemas, name)) continue;
    emitted.add(name);
    const raw = schemas[name];
    const resolved = resolveRef(raw, document, new Set());
    const nextRefs = new Set<string>();
    const fields = collectObjectFields(
      raw,
      document,
      nextRefs,
      new Set([`${schemaRefPrefix}${name}`]),
    );
    const variants =
      fields.length === 0
        ? collectVariants(
            raw,
            document,
            nextRefs,
            new Set([`${schemaRefPrefix}${name}`]),
          )
        : undefined;
    schemaRefs(raw, document, nextRefs, new Set([`${schemaRefPrefix}${name}`]));
    for (const ref of nextRefs) {
      if (!emitted.has(ref)) queue.push(ref);
    }
    types.push({
      id: typeId(name),
      name,
      type: schemaType(raw, document, new Set([`${schemaRefPrefix}${name}`]), {
        fullEnum: true,
      }),
      description: isRecord(resolved)
        ? asString(resolved.description)
        : undefined,
      fields,
      variants,
    });
  }

  return types.sort((a, b) => compareText(a.name, b.name));
}

export function projectOpenApiDocument(
  document: OpenApiDocument,
): ApiReferenceDocument {
  const grouped = new Map<string, ApiReferenceOperation[]>();
  const referenced = new Set<string>();
  const pathEntries = Object.entries(document.paths).sort(([a], [b]) =>
    compareText(a, b),
  );

  for (const [path, rawPathItem] of pathEntries) {
    const pathItem = resolveRef(rawPathItem, document, new Set());
    if (!isRecord(pathItem)) continue;
    const sharedParams = readParameters(
      pathItem.parameters,
      document,
      referenced,
    );
    for (const [method, rawOperation] of collectOperationsFromPathItem(
      pathItem,
    )) {
      const ownParams = readParameters(
        rawOperation.parameters,
        document,
        referenced,
      );
      const paramMap = new Map<string, ApiReferenceParameter>();
      for (const param of [...sharedParams, ...ownParams]) {
        paramMap.set(`${param.location}:${param.name}`, param);
      }
      const { answers, problems } = readResponses(
        rawOperation.responses,
        document,
        referenced,
      );
      const groupLabel = groupForOperation(path);
      const operation: ApiReferenceOperation = {
        id: slugify(`${method}-${path}`),
        method,
        path,
        summary: summaryForOperation(method, path, rawOperation),
        description: asString(rawOperation.description),
        operationId: asString(rawOperation.operationId),
        auth: authForOperation(rawOperation, document),
        parameters: [...paramMap.values()],
        requestBody: readPayload(
          rawOperation.requestBody,
          document,
          referenced,
        ),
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
    types: projectReferencedTypes(document, referenced),
  };
}
