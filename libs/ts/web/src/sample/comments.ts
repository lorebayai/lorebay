import type { RecordComments } from "../views/spaces/comments/comments-panel";
import type {
  CommentComposerDraft,
  CommentComposerMember,
} from "@lorebay/ui/comment-composer";
import type {
  CommentMessage,
  CommentRoot,
  CommentSend,
} from "@lorebay/ui/comment-thread";
import { world } from "@lorebay/ui/story-data";
import { useEffect, useRef, useState } from "react";
import { requiredFixture } from "./required-fixture";

export type CommentHost = "entry" | "result" | "file" | "proposal";

export type CommentScenario =
  | "populated"
  | "closed"
  | "empty"
  | "loading"
  | "error"
  | "offline"
  | "offline-long"
  | "viewer"
  | "focused"
  | "mention-picker"
  | "mention"
  | "reply"
  | "pending"
  | "pending-rejection"
  | "sent"
  | "failed"
  | "no-answer"
  | "length"
  | "sanitized"
  | "draft"
  | "versions"
  | "editing"
  | "edit-without-posting"
  | "delete-without-posting"
  | "edited-mention"
  | "delete-confirm"
  | "delete-solo-confirm"
  | "deleted-root"
  | "deleted-solo"
  | "owner-menu"
  | "owner-confirm"
  | "owner-removed"
  | "owner-archived"
  | "owner-archived-confirm"
  | "owner-archived-removed"
  | "owner-readonly"
  | "owner-readonly-confirm"
  | "owner-readonly-removed"
  | "unavailable"
  | "hidden-link"
  | "long"
  | "linked"
  | "late-linked"
  | "mention-inbox"
  | "phone"
  | "canceled"
  | "checkpoint"
  | "worst-case"
  | "passage-notes"
  | "previous-entry-link";

const dana = requiredFixture(
  world.people.find(({ id }) => id === "dana"),
  "Dana Brooks",
);
const priya = requiredFixture(
  world.people.find(({ id }) => id === "priya"),
  "Priya Nair",
);
const elena = requiredFixture(
  world.people.find(({ id }) => id === "elena"),
  "Elena Ortiz",
);
const viewerOnly = requiredFixture(
  world.people.find(({ id }) => id === "miles"),
  "Miles Carter",
);
const maya = world.commentAuthor;
const longName = "María de los Ángeles Fernández de Córdoba";

export const commentExamples = {
  entry: {
    id: "annual-billing",
    label: "Annual billing",
    named: "the Knowledge entry Annual billing",
    question: "Where can customers see the date of their next charge?",
    answer: "Under Billing, on the subscription page.",
    followUp: "Thanks. I’ll use that wording in the renewal reply.",
    draft: "I’ll add this to the renewal reply.",
    sanitized: "I’ve checked the billing example against the plan sheet.",
  },
  result: {
    id: "t19-result",
    label: "Crew FAQ and emails",
    named: "T-19’s result, Crew FAQ and emails",
    question: "Does the 25-user limit include dispatchers?",
    answer:
      "Yes. Anyone who signs in counts toward the limit, including dispatchers.",
    followUp: "Thanks. That answers the question in both launch emails.",
    draft: "I’ll check the wording in both launch emails.",
    sanitized: "I’ve checked the numbers in answer 4 against the plan sheet.",
  },
  file: {
    id: "faq",
    label: "Crew FAQ",
    named: "the file Crew FAQ",
    question: "Can support quote answer 4 in the help center?",
    answer: "Yes. The user limit matches the plan sheet.",
    followUp: "Thanks. I’ll link to the plan sheet too.",
    draft: "I’ll check the help center link.",
    sanitized: "I checked the link in the latest file.",
  },
  proposal: {
    id: "R-55",
    label: "Crew plan limits",
    named: "the Knowledge proposal Crew plan limits (R-55)",
    question: "Does the 25-user limit include dispatchers?",
    answer:
      "Yes. Anyone who signs in counts toward the limit, including dispatchers.",
    followUp: "Thanks. The FAQ can say so too.",
    draft: "I’ll check this against the plan sheet before we approve.",
    sanitized: "I’ve checked the user limit against the plan sheet.",
  },
};

type Message = CommentMessage & { version: number };
type Thread = Message & { replies?: readonly Message[] };
type MentionUpdate = {
  recipientId: string;
  commentId: string;
};
type Discussion = {
  comments: readonly Thread[];
  nextNumber: number;
  updates: readonly MentionUpdate[];
};

function peopleFor(host: CommentHost, state: CommentScenario) {
  const speaker = state === "worst-case" ? { ...maya, name: longName } : maya;
  const owner = state.startsWith("owner");
  const reviewer = host === "proposal";
  return {
    speaker,
    owner,
    viewer:
      state === "viewer"
        ? viewerOnly
        : owner || state === "mention-inbox"
          ? dana
          : reviewer
            ? elena
            : speaker,
    members: [
      { id: dana.id, name: dana.name, role: "Owner", username: "dana" },
      { id: speaker.id, name: speaker.name, role: "Member", username: "maya" },
      { id: priya.id, name: priya.name, role: "Member", username: "priya" },
      ...(reviewer
        ? [
            {
              id: elena.id,
              name: elena.name,
              role: "Member",
              username: "elena",
            },
          ]
        : []),
      {
        id: viewerOnly.id,
        name: viewerOnly.name,
        role: "Viewer",
        username: viewerOnly.id,
      },
    ] satisfies readonly CommentComposerMember[],
  };
}

function proposalDiscussion(
  state: CommentScenario,
  author: typeof maya,
): Discussion {
  if (state === "empty") return { comments: [], nextNumber: 1, updates: [] };
  const exemplar = commentExamples.proposal;
  const question: Thread = {
    id: "main",
    author,
    version: 1,
    age: "2 h",
    text: exemplar.question,
    replies: [
      {
        id: "answer",
        author: elena,
        version: 1,
        age: "2 h",
        text: exemplar.answer,
      },
    ],
  };
  const comments = [question];
  if (state === "long") {
    question.replies = [
      ...(question.replies ?? []),
      {
        id: "reply-3",
        author: priya,
        version: 1,
        age: "1 h",
        text: "The plan sheet counts dispatchers the same way.",
      },
      {
        id: "reply-4",
        author,
        version: 1,
        age: "1 h",
        text: "Can support quote this answer when a crew asks?",
      },
      {
        id: "reply-5",
        author: dana,
        version: 1,
        age: "50 min",
        text: "Yes. Link to the plan sheet if anyone asks about an exception.",
      },
      {
        id: "reply-6",
        author: priya,
        version: 1,
        age: "45 min",
        text: "The FAQ link is live.",
      },
    ];
    comments.push(
      {
        id: "second-thread",
        author: priya,
        version: 1,
        age: "30 min",
        text: "Please keep the seat count the same in the FAQ and on the pricing page.",
      },
      {
        id: "third-thread",
        author: dana,
        version: 1,
        age: "20 min",
        text: "One last check before this is approved.",
        replies: [
          {
            id: "last-reply",
            author,
            version: 1,
            age: "10 min",
            text: "Done. The FAQ and the plan sheet agree.",
          },
        ],
      },
    );
  }
  return {
    comments,
    nextNumber: comments.reduce(
      (count, root) => count + 1 + (root.replies?.length ?? 0),
      1,
    ),
    updates: [],
  };
}

function initialDiscussion(
  host: CommentHost,
  state: CommentScenario,
  latest: number,
  author: typeof maya,
): Discussion {
  if (host === "proposal") return proposalDiscussion(state, author);
  if (state === "empty") {
    return { comments: [], nextNumber: 1, updates: [] };
  }
  const exemplar = commentExamples[host];
  const incoming = state === "linked" || state === "mention-inbox";
  const initialMention = incoming
    ? dana
    : state === "edited-mention"
      ? priya
      : undefined;
  const mentionText = initialMention
    ? `@${initialMention.name.split(" ")[0] ?? ""}`
    : "";
  const prefix = initialMention ? mentionText + " " : "";
  const question: Thread = {
    id: "main",
    author,
    version: state === "versions" || incoming ? latest - 1 : latest,
    age: "Nov 19",
    dateTime: "2026-11-19T09:20:00Z",
    text: prefix + exemplar.question,
    mentions: initialMention
      ? [{ id: initialMention.id, start: 0, end: mentionText.length }]
      : undefined,
    replies: [
      {
        id: "answer",
        author: dana,
        version: latest,
        age: "Nov 19",
        dateTime: "2026-11-19T09:28:00Z",
        text: exemplar.answer,
        edited: "Nov 19",
      },
      {
        id: "follow-up",
        author,
        version: latest,
        age: "Nov 20",
        dateTime: "2026-11-20T10:00:00Z",
        text: exemplar.followUp,
      },
    ],
  };
  const comments = [question];
  if (state === "late-linked") {
    comments.push(
      ...Array.from({ length: 35 }, (_, index) => ({
        id: `late-${String(index + 1)}`,
        author: dana,
        version: latest,
        age: "Nov 25",
        text: `Plan sheet follow-up ${String(index + 1)}.`,
      })),
    );
  }
  if (state === "long" || state === "offline-long" || state === "worst-case") {
    question.replies = [
      ...(question.replies ?? []),
      {
        id: "reply-3",
        author: priya,
        version: latest,
        age: "Nov 21",
        text: "The plan sheet already uses that wording.",
      },
      {
        id: "reply-4",
        author,
        version: latest,
        age: "Nov 22",
        text: "Can we use the same answer in the help center?",
      },
      {
        id: "reply-5",
        author: dana,
        version: latest,
        age: "Nov 22",
        text: "Yes. Link to the plan sheet if anyone asks about an exception.",
      },
      {
        id: "reply-6",
        author: priya,
        version: latest,
        age: "Nov 23",
        text: "The link is live.",
      },
    ];
    comments.push(
      {
        id: "second-thread",
        author: priya,
        version: latest,
        age: "Nov 24",
        text: "I’ve checked the wording against the plan sheet.",
      },
      {
        id: "third-thread",
        author: dana,
        version: latest,
        age: "Nov 25",
        text: "One last check before the next release.",
        replies: [
          {
            id: "last-reply",
            author,
            version: latest,
            age: "Nov 25",
            text: "Done. The plan sheet and help center agree.",
          },
        ],
      },
    );
  }
  return {
    comments,
    nextNumber: comments.reduce(
      (count, root) => count + 1 + (root.replies?.length ?? 0),
      1,
    ),
    updates: incoming ? [{ recipientId: dana.id, commentId: question.id }] : [],
  };
}

function messages(comments: readonly Thread[]) {
  return comments.flatMap((root) => [root, ...(root.replies ?? [])]);
}

function project(
  { version, ...message }: Message,
  latest: number,
): CommentMessage {
  return {
    ...message,
    versionLabel: version === latest ? undefined : `on v${String(version)}`,
  };
}

function updateMessage(
  comments: readonly Thread[],
  target: string,
  update: (message: Message) => Message,
): readonly Thread[] {
  return comments.map((root) =>
    root.id === target
      ? { ...root, ...update(root) }
      : root.replies?.some(({ id }) => id === target)
        ? {
            ...root,
            replies: root.replies.map((reply) =>
              reply.id === target ? update(reply) : reply,
            ),
          }
        : root,
  );
}

function deleteMessage(
  comments: readonly Thread[],
  target: string,
): readonly Thread[] {
  return comments.flatMap<Thread>((root) => {
    if (root.id === target) {
      return root.replies?.length
        ? [
            {
              ...root,
              deleted: true,
              text: "",
              mentions: undefined,
              sanitizationNotice: undefined,
              removedText: undefined,
            },
          ]
        : [];
    }
    const replies = root.replies?.filter(({ id }) => id !== target);
    if (root.deleted && !replies?.length) return [];
    return replies?.length !== root.replies?.length
      ? [{ ...root, replies }]
      : [root];
  });
}

export const sampleSecret = "\n\n[sample secret]";

function sanitizedMessage(
  text: string,
  mentions?: CommentComposerDraft["mentions"],
) {
  const index = text.indexOf(sampleSecret);
  if (index < 0) return { text, mentions, sanitizationNotice: undefined };
  return {
    text: text.slice(0, index),
    mentions: mentions?.filter(({ end }) => end <= index),
    sanitizationNotice: "1 secret removed before posting.",
  };
}

function sameMentions(
  a: CommentComposerDraft["mentions"] = [],
  b: CommentComposerDraft["mentions"] = [],
) {
  return (
    a.length === b.length &&
    a.every(({ id, start, end }, index) => {
      const other = b[index];
      return other?.id === id && other.start === start && other.end === end;
    })
  );
}

function appendUpdates(
  updates: Discussion["updates"],
  id: string,
  message: Message,
  allowed: readonly CommentComposerMember[],
  previous: readonly string[] = [],
) {
  const mentioned = new Set(message.mentions?.map(({ id }) => id));
  const additions = allowed
    .filter(({ id }) => mentioned.has(id) && !previous.includes(id))
    .map(({ id: recipientId }) => ({ recipientId, commentId: id }));
  return additions.length ? [...updates, ...additions] : updates;
}

export function useCommentsStory(
  host: CommentHost,
  state: CommentScenario,
  version: number,
  latest: number,
  named?: { id: string; label: string; named: string },
) {
  const {
    viewer,
    speaker,
    owner,
    members: allMembers,
  } = peopleFor(host, state);
  const members = allMembers.filter(({ id }) => id !== viewer.id);
  const [discussion, setDiscussion] = useState(() =>
    initialDiscussion(host, state, latest, speaker),
  );
  const canonical = useRef(discussion);
  const firstFailure = useRef(
    state === "failed" || state === "pending-rejection",
  );
  const [status, setStatus] = useState<RecordComments["status"]>(
    state === "loading" || state === "error" || state === "offline"
      ? state
      : "ready",
  );
  const [page, setPage] = useState(
    state === "long" || state === "offline-long" || state === "worst-case"
      ? 1
      : Infinity,
  );
  useEffect(() => {
    if (state !== "offline-long") return;
    function goOffline() {
      setStatus("offline");
    }
    window.addEventListener("offline", goOffline);
    return () => {
      window.removeEventListener("offline", goOffline);
    };
  }, [state]);
  const [linked, setLinked] = useState(
    state === "late-linked"
      ? "late-35"
      : state === "linked"
        ? "main"
        : undefined,
  );
  const example = { ...commentExamples[host], ...named };
  const archived = state.startsWith("owner-archived");
  const readOnly = state.startsWith("owner-readonly");
  const canWriteInSpace = !archived && !readOnly && viewer.id !== viewerOnly.id;
  const canWrite = status === "ready" && canWriteInSpace;
  const canModerate = status === "ready" && owner;
  const editOnly = state === "edit-without-posting";
  const deleteOnly = state === "delete-without-posting";

  function commit(next: Discussion) {
    canonical.current = next;
    setDiscussion(next);
  }

  function target(id: string, action: "edit" | "delete" | "remove") {
    const message = messages(canonical.current.comments).find(
      (item) => item.id === id,
    );
    if (!message || message.deleted || message.removedText)
      throw new Error("Comment unavailable");
    if (
      action === "remove"
        ? !canModerate || message.author.id === viewer.id
        : !canWrite || message.author.id !== viewer.id
    ) {
      throw new Error("Comment action unavailable");
    }
    return message;
  }

  async function post({ text, mentions, replyToId }: CommentSend) {
    if (!canWrite || !text.trim() || Array.from(text).length > 5_000)
      throw new Error("Comment unavailable");
    await new Promise((resolve) =>
      setTimeout(
        resolve,
        (state === "pending" || state === "pending-rejection") &&
          canonical.current.nextNumber === 4 &&
          (state !== "pending-rejection" || firstFailure.current)
          ? 20_000
          : 180,
      ),
    );
    if (firstFailure.current) {
      firstFailure.current = false;
      throw new Error("Temporary send failure");
    }
    const current = canonical.current;
    const parent =
      replyToId &&
      current.comments.find(
        (root) =>
          root.id === replyToId ||
          root.replies?.some(({ id }) => id === replyToId),
      );
    if (replyToId && !parent) throw new Error("Reply target unavailable");
    const id = `comment-${String(current.nextNumber)}`;
    const comment: Message = {
      id,
      author: viewer,
      age: "Just now",
      version,
      ...sanitizedMessage(text, mentions),
    };
    if (!comment.text.trim()) throw new Error("Comment is empty");
    commit({
      comments: parent
        ? current.comments.map((root) =>
            root.id === parent.id
              ? { ...root, replies: [...(root.replies ?? []), comment] }
              : root,
          )
        : [...current.comments, comment],
      nextNumber: current.nextNumber + 1,
      updates: appendUpdates(current.updates, id, comment, members),
    });
    setPage(Infinity);
    return id;
  }

  const all = messages(discussion.comments);
  const projected: readonly CommentRoot[] = discussion.comments
    .slice(0, page)
    .map((root) => ({
      ...project(root, latest),
      replies: root.replies?.map((reply) => project(reply, latest)),
    }));
  const linkMissing =
    linked !== undefined && !all.some(({ id }) => id === linked);
  const record: RecordComments = {
    namespaceId: world.org.id,
    recordId: `${world.org.id}:crew:${host}:${example.id}`,
    recordLabel: example.named,
    comments: projected,
    totalCount: all.length,
    viewerId: viewer.id,
    members,
    status,
    outcomes:
      state === "no-answer"
        ? new Map([[undefined, { kind: "unknown" }]])
        : undefined,
    linkedCommentId: linkMissing ? undefined : linked,
    unavailableLink:
      state === "unavailable" || state === "hidden-link" || linkMissing,
    readOnlyReason: archived
      ? "This space is archived. You can read along."
      : readOnly
        ? "This space is read-only. You can read along."
        : undefined,
    onRetry: () => {
      setStatus("ready");
    },
    onSend: canWrite && !editOnly && !deleteOnly ? post : undefined,
    onEdit:
      canWrite && !deleteOnly
        ? (id, text, metadata) => {
            const message = target(id, "edit");
            if (!text.trim() || Array.from(text).length > 5_000)
              throw new Error("Comment unavailable");
            const corrected = sanitizedMessage(text, metadata?.mentions);
            if (!corrected.text.trim()) throw new Error("Comment is empty");
            if (
              message.text === corrected.text &&
              sameMentions(message.mentions, corrected.mentions)
            )
              return;
            const changed = { ...message, ...corrected, edited: "Just now" };
            const current = canonical.current;
            commit({
              ...current,
              comments: updateMessage(current.comments, id, () => changed),
              updates: appendUpdates(
                current.updates,
                id,
                changed,
                members,
                message.mentions?.flatMap(({ id }) => (id ? [id] : [])),
              ),
            });
          }
        : undefined,
    onDelete:
      canWrite && !editOnly
        ? (id) => {
            target(id, "delete");
            const current = canonical.current;
            commit({
              ...current,
              comments: deleteMessage(current.comments, id),
            });
          }
        : undefined,
    onRemoveText: canModerate
      ? (id) => {
          target(id, "remove");
          const current = canonical.current;
          commit({
            ...current,
            comments: updateMessage(current.comments, id, (comment) => ({
              ...comment,
              text: "",
              mentions: undefined,
              sanitizationNotice: undefined,
              removedText: {
                by: "Dana",
                on: host === "proposal" ? "Nov 25" : "Nov 19",
              },
            })),
          });
        }
      : undefined,
    onReadMore:
      page < discussion.comments.length
        ? () => {
            setPage((current) => current + 1);
          }
        : undefined,
  };

  const update = discussion.updates.findLast(
    ({ recipientId }) => recipientId === viewer.id,
  );
  const mentioned = update && all.find(({ id }) => id === update.commentId);
  const quote = mentioned?.text.replace(/^@\S+\s+/u, "").split("\n", 1)[0];
  return { record, viewer, canWriteInSpace, setLinked, update, quote };
}
