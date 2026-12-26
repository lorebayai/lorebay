export type ApiAuth = "none" | "bearer" | "optional";

export type ApiReferenceTypeRef = {
  name: string;
  id: string;
};

export type ApiReferenceField = {
  name: string;
  type: string;
  typeRefs?: readonly ApiReferenceTypeRef[];
  required: boolean;
  description?: string;
};

export type ApiReferenceParameter = {
  name: string;
  location: string;
  required: boolean;
  type: string;
  typeRefs?: readonly ApiReferenceTypeRef[];
  description?: string;
};

export type ApiReferenceVariant = {
  name: string;
  type: string;
  typeRefs?: readonly ApiReferenceTypeRef[];
  description?: string;
  fields: readonly ApiReferenceField[];
};

export type ApiReferenceMedia = {
  contentType: string;
  schemaSummary: string;
  typeRefs?: readonly ApiReferenceTypeRef[];
  fields: readonly ApiReferenceField[];
  variants?: readonly ApiReferenceVariant[];
};

export type ApiReferencePayload = {
  required?: boolean;
  description?: string;
  media: readonly ApiReferenceMedia[];
};

export type ApiReferenceAnswer = {
  status: string;
  description?: string;
  media: readonly ApiReferenceMedia[];
};

export type ApiReferenceProblem = {
  status: string;
  codes: readonly string[];
  detail?: string;
  description?: string;
};

export type ApiReferenceOperation = {
  id: string;
  method: string;
  path: string;
  summary: string;
  description?: string;
  operationId?: string;
  auth: ApiAuth;
  parameters: readonly ApiReferenceParameter[];
  requestBody?: ApiReferencePayload;
  answers: readonly ApiReferenceAnswer[];
  problems: readonly ApiReferenceProblem[];
};

export type ApiReferenceGroup = {
  id: string;
  label: string;
  operations: readonly ApiReferenceOperation[];
};

export type ApiReferenceType = {
  id: string;
  name: string;
  type: string;
  description?: string;
  fields: readonly ApiReferenceField[];
  variants?: readonly ApiReferenceVariant[];
};

export type ApiReferenceDocument = {
  title: string;
  version: string;
  description?: string;
  groups: readonly ApiReferenceGroup[];
  types: readonly ApiReferenceType[];
};

export type ApiReferenceViewProps = {
  apiBase: string;
  backHref?: string;
  onNavigate?: (href: string) => void;
} & (
  | { state: "ready"; document: ApiReferenceDocument }
  | { state: "loading" }
  | {
      state: "error";
      detail?: string;
      onRetry?: () => void;
      retryHref?: string;
    }
);

export function sharedPathPrefix(paths: readonly string[]): string {
  const unique = [...new Set(paths)];
  if (unique.length < 2) return "";
  const split = unique.map((path) => path.split("/"));
  const minLength = Math.min(...split.map((parts) => parts.length));
  let shared = 0;
  // Keep at least one segment on every shortened path.
  while (shared < minLength - 1) {
    const segment = split[0]?.[shared];
    if (
      segment === undefined ||
      !split.every((parts) => parts[shared] === segment)
    ) {
      break;
    }
    shared += 1;
  }
  return split[0]?.slice(0, shared).join("/") ?? "";
}
