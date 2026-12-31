import { z } from "zod";

import { endpoint } from "./endpoint";
import { taskId } from "./tasks";

export const commentRecordKind = z.enum([
  "file",
  "entry",
  "proposal",
  "result",
]);
export type CommentRecordKind = z.infer<typeof commentRecordKind>;

export const commentState = z.enum(["live", "deleted", "text_removed"]);
export type CommentState = z.infer<typeof commentState>;

export const commentNumber = z.string().regex(/^[1-9]\d*$/u);

export const commentRecordTarget = z.discriminatedUnion("recordKind", [
  z.object({ recordKind: z.literal("file"), record: z.uuid() }),
  z.object({ recordKind: z.literal("proposal"), record: z.uuid() }),
  z.object({ recordKind: z.literal("result"), record: taskId }),
  z.object({
    recordKind: z.literal("entry"),
    record: z.string().regex(/^K-[1-9]\d*$/iu),
  }),
]);
export type CommentRecordTarget = z.infer<typeof commentRecordTarget>;

const commentPerson = z.object({
  id: z.uuid(),
  name: z.string(),
  former: z.boolean().optional(),
});

export const commentMention = z.object({
  id: z.uuid(),
  username: z.string(),
  name: z.string(),
});
export type CommentMention = z.infer<typeof commentMention>;

export const commentVersion = z.object({
  id: z.uuid().nullable(),
  number: z.number().int().positive(),
  is_latest: z.boolean(),
});

export const commentItem = z.object({
  id: z.uuid(),
  number: z.number().int().positive(),
  thread: z.number().int().positive().nullable(),
  record: z.object({
    kind: commentRecordKind,
    id: z.string(),
  }),
  version: commentVersion.nullable(),
  author: commentPerson,
  state: commentState,
  body: z.string().nullable(),
  mentions: z.array(commentMention),
  created_at: z.string(),
  edited_at: z.string().nullable(),
  removed_by: commentPerson.nullable(),
  removed_at: z.string().nullable(),
});
export type CommentItem = z.infer<typeof commentItem>;

export const commentPage = z.object({
  count: z.number().int().nonnegative(),
  items: z.array(commentItem),
  next_cursor: z.string().nullable(),
});
export type CommentPage = z.infer<typeof commentPage>;

export const commentResponse = z.object({
  outcome: z.literal("done"),
  comment: commentItem,
  removed: z.array(z.string()),
});
export type CommentResponse = z.infer<typeof commentResponse>;

export const deleteCommentResponse = z.object({
  outcome: z.literal("done"),
});
export type DeleteCommentResponse = z.infer<typeof deleteCommentResponse>;

export const removeCommentResponse = z.object({
  outcome: z.literal("done"),
  comment: commentItem,
});
export type RemoveCommentResponse = z.infer<typeof removeCommentResponse>;

const listFields = {
  cursor: z.string().min(1).optional(),
  limit: z.number().int().min(1).max(100).optional(),
};
const addFields = {
  body: z.string().min(1),
  reply_to: z.number().int().positive().optional(),
  version: z.number().int().positive().optional(),
};
const editFields = {
  comment: commentNumber,
  body: z.string().min(1),
};
const deleteFields = {
  comment: commentNumber,
};
const removeTextFields = {
  comment: commentNumber,
  confirm: z.literal(true),
};

const fileScope = z.object({
  namespace: z.string(),
  space: z.string(),
  file: z.string(),
});
const entryScope = z.object({
  namespace: z.string(),
  space: z.string(),
  key: z.string(),
});
const proposalScope = z.object({
  namespace: z.string(),
  space: z.string(),
  proposal: z.string(),
});
const resultScope = z.object({
  namespace: z.string(),
  space: z.string(),
  task: z.string(),
});

const filePath =
  "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments";
const entryPath =
  "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments";
const proposalPath =
  "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments";
const resultPath =
  "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments";

export const listFileComments = endpoint({
  method: "GET",
  path: filePath,
  input: fileScope.extend(listFields),
  answer: commentPage,
  surface: "comments",
  caller: "web_session",
});
export const addFileComment = endpoint({
  method: "POST",
  path: filePath,
  input: fileScope.extend(addFields),
  answer: commentResponse,
  surface: "comments",
  caller: "web_session",
});
export const editFileComment = endpoint({
  method: "PATCH",
  path: `${filePath}/{comment}`,
  input: fileScope.extend(editFields),
  answer: commentResponse,
  surface: "comments",
  caller: "web_session",
});
export const deleteFileComment = endpoint({
  method: "DELETE",
  path: `${filePath}/{comment}`,
  queryInput: true,
  input: fileScope.extend(deleteFields),
  answer: deleteCommentResponse,
  surface: "comments",
  caller: "web_session",
});
export const removeFileCommentText = endpoint({
  method: "DELETE",
  path: `${filePath}/{comment}/text`,
  input: fileScope.extend(removeTextFields),
  answer: removeCommentResponse,
  surface: "comments",
  caller: "web_session",
});

export const listEntryComments = endpoint({
  method: "GET",
  path: entryPath,
  input: entryScope.extend(listFields),
  answer: commentPage,
  surface: "comments",
  caller: "web_session",
});
export const addEntryComment = endpoint({
  method: "POST",
  path: entryPath,
  input: entryScope.extend(addFields),
  answer: commentResponse,
  surface: "comments",
  caller: "web_session",
});
export const editEntryComment = endpoint({
  method: "PATCH",
  path: `${entryPath}/{comment}`,
  input: entryScope.extend(editFields),
  answer: commentResponse,
  surface: "comments",
  caller: "web_session",
});
export const deleteEntryComment = endpoint({
  method: "DELETE",
  path: `${entryPath}/{comment}`,
  queryInput: true,
  input: entryScope.extend(deleteFields),
  answer: deleteCommentResponse,
  surface: "comments",
  caller: "web_session",
});
export const removeEntryCommentText = endpoint({
  method: "DELETE",
  path: `${entryPath}/{comment}/text`,
  input: entryScope.extend(removeTextFields),
  answer: removeCommentResponse,
  surface: "comments",
  caller: "web_session",
});

export const listProposalComments = endpoint({
  method: "GET",
  path: proposalPath,
  input: proposalScope.extend(listFields),
  answer: commentPage,
  surface: "comments",
  caller: "web_session",
});
export const addProposalComment = endpoint({
  method: "POST",
  path: proposalPath,
  input: proposalScope.extend(addFields),
  answer: commentResponse,
  surface: "comments",
  caller: "web_session",
});
export const editProposalComment = endpoint({
  method: "PATCH",
  path: `${proposalPath}/{comment}`,
  input: proposalScope.extend(editFields),
  answer: commentResponse,
  surface: "comments",
  caller: "web_session",
});
export const deleteProposalComment = endpoint({
  method: "DELETE",
  path: `${proposalPath}/{comment}`,
  queryInput: true,
  input: proposalScope.extend(deleteFields),
  answer: deleteCommentResponse,
  surface: "comments",
  caller: "web_session",
});
export const removeProposalCommentText = endpoint({
  method: "DELETE",
  path: `${proposalPath}/{comment}/text`,
  input: proposalScope.extend(removeTextFields),
  answer: removeCommentResponse,
  surface: "comments",
  caller: "web_session",
});

export const listResultComments = endpoint({
  method: "GET",
  path: resultPath,
  input: resultScope.extend(listFields),
  answer: commentPage,
  surface: "comments",
  caller: "web_session",
});
export const addResultComment = endpoint({
  method: "POST",
  path: resultPath,
  input: resultScope.extend(addFields),
  answer: commentResponse,
  surface: "comments",
  caller: "web_session",
});
export const editResultComment = endpoint({
  method: "PATCH",
  path: `${resultPath}/{comment}`,
  input: resultScope.extend(editFields),
  answer: commentResponse,
  surface: "comments",
  caller: "web_session",
});
export const deleteResultComment = endpoint({
  method: "DELETE",
  path: `${resultPath}/{comment}`,
  queryInput: true,
  input: resultScope.extend(deleteFields),
  answer: deleteCommentResponse,
  surface: "comments",
  caller: "web_session",
});
export const removeResultCommentText = endpoint({
  method: "DELETE",
  path: `${resultPath}/{comment}/text`,
  input: resultScope.extend(removeTextFields),
  answer: removeCommentResponse,
  surface: "comments",
  caller: "web_session",
});
