export type ApiMethod = "GET" | "POST" | "PATCH" | "PUT" | "DELETE";

export type ApiReferenceField = {
  name: string;
  type: string;
  required: boolean;
  description?: string;
};

export type ApiReferenceParameter = {
  name: string;
  location: string;
  required: boolean;
  type: string;
  description?: string;
};

export type ApiReferencePayload = {
  contentType: string;
  required?: boolean;
  schemaSummary: string;
  fields: readonly ApiReferenceField[];
};

export type ApiReferenceAnswer = {
  status: string;
  description?: string;
  contentType?: string;
  schemaSummary?: string;
  fields: readonly ApiReferenceField[];
};

export type ApiReferenceProblem = {
  status: string;
  codes: readonly string[];
  description?: string;
};

export type ApiReferenceOperation = {
  id: string;
  method: ApiMethod;
  path: string;
  summary: string;
  description?: string;
  operationId?: string;
  auth: "none" | "bearer";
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

export type ApiReferenceDocument = {
  title: string;
  version: string;
  description?: string;
  groups: readonly ApiReferenceGroup[];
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
