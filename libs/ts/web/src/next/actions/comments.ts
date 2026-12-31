"use server";

import { z } from "zod";
import {
  addEntryComment,
  addFileComment,
  addProposalComment,
  addResultComment,
  commentNumber,
  commentRecordKind,
  commentRecordTarget,
  deleteEntryComment,
  deleteFileComment,
  deleteProposalComment,
  deleteResultComment,
  editEntryComment,
  editFileComment,
  editProposalComment,
  editResultComment,
  removeEntryCommentText,
  removeFileCommentText,
  removeProposalCommentText,
  removeResultCommentText,
  type CommentRecordTarget,
} from "../../api/comments";
import { getNamespace } from "../../api/namespaces";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import { answerAction } from "./answer-action";

const baseInput = z.object({
  namespace: z.uuid(),
  space: z.uuid(),
  recordKind: commentRecordKind,
  record: z.string().min(1),
  viewer: z.string().min(1),
  idempotencyKey: z.uuidv7(),
});

const addInput = baseInput.extend({
  body: z.string().min(1),
  replyTo: z.number().int().positive().optional(),
  version: z.number().int().positive().optional(),
});

const editInput = baseInput.extend({
  comment: commentNumber,
  body: z.string().min(1),
});

const deleteInput = baseInput.extend({
  comment: commentNumber,
});

const removeTextInput = baseInput.extend({
  comment: commentNumber,
  confirm: z.literal(true),
});

async function authorize(namespaceId: string, viewer: string) {
  await requireViewer(await requestAddress());
  if (!isReleased("comments", await readReleasedSurfaces()))
    throw new WebApiError(404, "not_found.generic", "problem");
  const namespace = await call(getNamespace, { namespace: namespaceId });
  if (namespace.person_id !== viewer)
    throw new WebApiError(403, "access.denied", "problem");
}

function parseTarget(
  recordKind: z.infer<typeof commentRecordKind>,
  record: string,
) {
  return commentRecordTarget.safeParse({ recordKind, record });
}

function run<T>(work: () => Promise<T>) {
  return answerAction(work, { messageKey: "web.comments.panel.unavailable" });
}

const rejected = {
  ok: false as const,
  code: "rejected",
  detail: undefined,
};

function dispatchAdd(
  scope: { namespace: string; space: string },
  target: CommentRecordTarget,
  payload: { body: string; reply_to?: number; version?: number },
  idempotencyKey: string,
) {
  const options = { idempotencyKey };
  switch (target.recordKind) {
    case "file":
      return call(
        addFileComment,
        { ...scope, file: target.record, ...payload },
        options,
      );
    case "entry":
      return call(
        addEntryComment,
        { ...scope, key: target.record, ...payload },
        options,
      );
    case "proposal":
      return call(
        addProposalComment,
        { ...scope, proposal: target.record, ...payload },
        options,
      );
    case "result":
      return call(
        addResultComment,
        { ...scope, task: target.record, ...payload },
        options,
      );
  }
}

function dispatchEdit(
  scope: { namespace: string; space: string },
  target: CommentRecordTarget,
  payload: { comment: string; body: string },
  idempotencyKey: string,
) {
  const options = { idempotencyKey };
  switch (target.recordKind) {
    case "file":
      return call(
        editFileComment,
        { ...scope, file: target.record, ...payload },
        options,
      );
    case "entry":
      return call(
        editEntryComment,
        { ...scope, key: target.record, ...payload },
        options,
      );
    case "proposal":
      return call(
        editProposalComment,
        { ...scope, proposal: target.record, ...payload },
        options,
      );
    case "result":
      return call(
        editResultComment,
        { ...scope, task: target.record, ...payload },
        options,
      );
  }
}

function dispatchDelete(
  scope: { namespace: string; space: string },
  target: CommentRecordTarget,
  comment: string,
  idempotencyKey: string,
) {
  const options = { idempotencyKey };
  switch (target.recordKind) {
    case "file":
      return call(
        deleteFileComment,
        { ...scope, file: target.record, comment },
        options,
      );
    case "entry":
      return call(
        deleteEntryComment,
        { ...scope, key: target.record, comment },
        options,
      );
    case "proposal":
      return call(
        deleteProposalComment,
        { ...scope, proposal: target.record, comment },
        options,
      );
    case "result":
      return call(
        deleteResultComment,
        { ...scope, task: target.record, comment },
        options,
      );
  }
}

function dispatchRemoveText(
  scope: { namespace: string; space: string },
  target: CommentRecordTarget,
  comment: string,
  idempotencyKey: string,
) {
  const options = { idempotencyKey };
  switch (target.recordKind) {
    case "file":
      return call(
        removeFileCommentText,
        { ...scope, file: target.record, comment, confirm: true },
        options,
      );
    case "entry":
      return call(
        removeEntryCommentText,
        { ...scope, key: target.record, comment, confirm: true },
        options,
      );
    case "proposal":
      return call(
        removeProposalCommentText,
        { ...scope, proposal: target.record, comment, confirm: true },
        options,
      );
    case "result":
      return call(
        removeResultCommentText,
        { ...scope, task: target.record, comment, confirm: true },
        options,
      );
  }
}

export async function addCommentAction(input: z.input<typeof addInput>) {
  const checked = addInput.safeParse(input);
  if (!checked.success) return rejected;
  const target = parseTarget(checked.data.recordKind, checked.data.record);
  if (!target.success) return rejected;
  const { namespace, space, viewer, idempotencyKey, body, replyTo, version } =
    checked.data;
  return run(async () => {
    await authorize(namespace, viewer);
    return dispatchAdd(
      { namespace, space },
      target.data,
      {
        body,
        ...(replyTo !== undefined ? { reply_to: replyTo } : {}),
        ...(version !== undefined ? { version } : {}),
      },
      idempotencyKey,
    );
  });
}

export async function editCommentAction(input: z.input<typeof editInput>) {
  const checked = editInput.safeParse(input);
  if (!checked.success) return rejected;
  const target = parseTarget(checked.data.recordKind, checked.data.record);
  if (!target.success) return rejected;
  const { namespace, space, viewer, idempotencyKey, comment, body } =
    checked.data;
  return run(async () => {
    await authorize(namespace, viewer);
    return dispatchEdit(
      { namespace, space },
      target.data,
      { comment, body },
      idempotencyKey,
    );
  });
}

export async function deleteCommentAction(input: z.input<typeof deleteInput>) {
  const checked = deleteInput.safeParse(input);
  if (!checked.success) return rejected;
  const target = parseTarget(checked.data.recordKind, checked.data.record);
  if (!target.success) return rejected;
  const { namespace, space, viewer, idempotencyKey, comment } = checked.data;
  return run(async () => {
    await authorize(namespace, viewer);
    return dispatchDelete(
      { namespace, space },
      target.data,
      comment,
      idempotencyKey,
    );
  });
}

export async function removeCommentTextAction(
  input: z.input<typeof removeTextInput>,
) {
  const checked = removeTextInput.safeParse(input);
  if (!checked.success) return rejected;
  const target = parseTarget(checked.data.recordKind, checked.data.record);
  if (!target.success) return rejected;
  const { namespace, space, viewer, idempotencyKey, comment } = checked.data;
  return run(async () => {
    await authorize(namespace, viewer);
    return dispatchRemoveText(
      { namespace, space },
      target.data,
      comment,
      idempotencyKey,
    );
  });
}
