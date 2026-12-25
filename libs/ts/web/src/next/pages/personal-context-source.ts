import { z } from "zod";

import type { WebMessageKey } from "../../../messages";
import { getPersonalContext } from "../../api/personal-context";
import { newIdempotencyKey } from "../../shell/action-result";
import type {
  PersonalContextAgent,
  PersonalContextDocument,
  PersonalContextProposal,
  PersonalContextSource,
  PersonalContextWriter,
} from "../../views/spaces/knowledge/personal-context/personal-context-model";
import {
  approvePersonalContextAction,
  declinePersonalContextAction,
  deletePersonalContextAction,
  previewDeletePersonalContextAction,
  previewSharePersonalContextAction,
  savePersonalContextAction,
  sharePersonalContextAction,
} from "../actions/personal-context";

type ApiDocument = z.output<typeof getPersonalContext.answer>;
type ApiWriter = NonNullable<ApiDocument["writer"]>;

const problem = z.object({
  code: z.string(),
  detail: z.string().optional(),
  messageKey: z.string().optional(),
});

function agentWriter(
  writer: Extract<ApiWriter, { kind: "agent" }>,
): PersonalContextAgent {
  return {
    kind: "agent",
    id: writer.id,
    name: writer.name,
    vendor: writer.vendor,
  };
}

function viewWriter(writer: ApiWriter): PersonalContextWriter {
  return writer.kind === "agent"
    ? agentWriter(writer)
    : { kind: "person", id: writer.id, name: writer.name };
}

function viewDocument(document: ApiDocument): PersonalContextDocument {
  const first = document.proposals?.[0];
  const proposal: PersonalContextProposal | undefined = first
    ? {
        id: first.id,
        text: first.text,
        writer: agentWriter(first.writer),
        createdAt: first.created_at,
      }
    : undefined;
  return {
    revision: document.revision,
    text: document.text,
    ...(proposal ? { proposal } : {}),
    writer: document.writer ? viewWriter(document.writer) : null,
    approvedBy: document.approved_by,
    updatedAt: document.updated_at,
    disclosure: document.disclosure,
  };
}

type Answered = { ok: true } | { ok: false; code: string };

export function personalContextSource(
  {
    webBase,
    namespace,
    space,
  }: { webBase: string; namespace: string; space: string },
  onSignedOut: () => void,
): PersonalContextSource {
  const scope = { namespace, space };
  let pending: { marker: string; key: string } | undefined;

  function keyFor(marker: string) {
    if (pending?.marker !== marker)
      pending = { marker, key: newIdempotencyKey() };
    return pending.key;
  }

  async function answered<T extends Answered>(
    marker: string,
    send: (idempotencyKey: string) => Promise<T>,
  ): Promise<T> {
    const key = keyFor(marker);
    const result = await send(key);
    if (result.ok || result.code !== "unavailable") pending = undefined;
    return result;
  }

  function markerOf(...parts: readonly unknown[]) {
    return JSON.stringify(parts);
  }

  return {
    read: async (signal) => {
      const query = new URLSearchParams(scope);
      const response = await fetch(
        `${webBase.replace(/\/+$/u, "")}/web/personal-context?${query.toString()}`,
        { signal, cache: "no-store" },
      );
      if (response.status === 401) {
        onSignedOut();
        return { ok: false, code: "auth.unauthorized" };
      }
      const raw: unknown = await response.json().catch(() => undefined);
      if (!response.ok) {
        const failure = problem.safeParse(raw);
        return failure.success
          ? {
              ok: false,
              code: failure.data.code,
              ...(failure.data.detail !== undefined
                ? { detail: failure.data.detail }
                : {}),
              ...(failure.data.messageKey !== undefined
                ? { messageKey: failure.data.messageKey as WebMessageKey }
                : {}),
            }
          : { ok: false, code: "server.invalid_answer" };
      }
      const parsed = getPersonalContext.answer.safeParse(raw);
      if (!parsed.success) return { ok: false, code: "server.invalid_answer" };
      return { ok: true, value: viewDocument(parsed.data) };
    },
    save: (input) =>
      answered(markerOf("save", input.revision, input.text), (idempotencyKey) =>
        savePersonalContextAction({ ...scope, ...input, idempotencyKey }),
      ),
    previewDelete: (input) =>
      previewDeletePersonalContextAction({ ...scope, ...input }),
    delete: (input) =>
      answered(markerOf("delete", input.revision), (idempotencyKey) =>
        deletePersonalContextAction({ ...scope, ...input, idempotencyKey }),
      ),
    approve: (input) =>
      answered(
        markerOf("approve", input.revision, input.proposal),
        (idempotencyKey) =>
          approvePersonalContextAction({ ...scope, ...input, idempotencyKey }),
      ),
    decline: (input) =>
      answered(
        markerOf("decline", input.revision, input.proposal),
        (idempotencyKey) =>
          declinePersonalContextAction({ ...scope, ...input, idempotencyKey }),
      ),
    previewShare: (input) =>
      previewSharePersonalContextAction({ ...scope, ...input }),
    share: async (input) => {
      const result = await answered(
        markerOf(
          "share",
          input.revision,
          input.firstLine,
          input.lastLine,
          input.path,
          input.summary,
        ),
        (idempotencyKey) =>
          sharePersonalContextAction({ ...scope, ...input, idempotencyKey }),
      );
      if (!result.ok && result.code === "unavailable")
        throw new Error(result.detail ?? "unavailable");
      return result;
    },
  };
}
