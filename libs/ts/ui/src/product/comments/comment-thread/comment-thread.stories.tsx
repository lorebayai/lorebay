import type { Meta, StoryObj } from "@storybook/react-vite";
import { userEvent, waitFor, within } from "storybook/test";
import { ListChecks } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { Tile, type TileProps } from "../../../primitives/tile";
import { Tray, TrayHeader } from "../../../primitives/tray";
import {
  CommentComposer,
  ReadOnlyCommentComposer,
  type CommentComposerDraft,
} from "../comment-composer/comment-composer";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { rightToLeftThread } from "../../story-data/right-to-left";
import { agent, member, person, world } from "../../story-data/world";
import {
  CommentThread,
  CommentThreadAnchor,
  CommentThreadDisclosure,
  type CommentMessage,
  type CommentThreadProps,
  type CommentRoot,
  type CommentSend,
} from "./comment-thread";
import styles from "./comment-thread-stories.module.css";

const states = [
  "Empty",
  "One comment",
  "Replies",
  "Editing",
  "Edited",
  "Deleted",
  "12 replies",
  "Worst case",
] as const;

type ThreadState = (typeof states)[number];

function author(name: string) {
  const record = person(name);
  if (!record)
    throw new Error("Comment authors must belong to the sample cast");
  return record;
}

const me = author(world.me.person);
const mentionNames = world.people.map(({ name }) => name);
const members = world.people
  .filter(({ id }) => id !== me.id)
  .map(({ id }) => {
    const record = member(id);
    if (!record)
      throw new Error(
        "Thread mentions require organization memberships in the sample cast",
      );
    return record;
  });

function message(
  id: string,
  by: string,
  age: string,
  text: string,
): CommentMessage {
  return { id, author: author(by), age, text };
}

function discountComment(name: string) {
  const record = world.comments.find(
    (comment) => comment.on === "T-44" && comment.by === name,
  );
  if (!record)
    throw new Error(
      "The discount thread requires a comment from each sample participant",
    );
  return message(author(name).id, name, record.age, record.text);
}

const root = discountComment("Priya Nair");
const firstReply = discountComment("Dana Brooks");
const ownReply = discountComment(me.name);

const more = (
  [
    [
      "Miles Carter",
      "35 min",
      "Checked the Pricing page: 20% shows on the student plan.",
    ],
    ["Priya Nair", "30 min", "Good. Does it apply to yearly plans too?"],
    ["Dana Brooks", "28 min", "Yes, both. Line 4 covers yearly."],
    [
      "Alex Novak",
      "25 min",
      "Invoicing reads the same rule, so nothing changes there.",
    ],
    ["Priya Nair", "20 min", "Then I'll mark the old rules as retired."],
    [
      "Miles Carter",
      "18 min",
      "Support macros still quote 15%. I'll fix them today.",
    ],
    [
      "Elena Ortiz",
      "15 min",
      "Thanks, Miles. Tell me when the macros are done.",
    ],
    ["Miles Carter", "9 min", "Macros are updated."],
    [
      "Dana Brooks",
      "6 min",
      "@Elena the Q4 forecast uses the old rate. I'll run it again.",
    ],
    ["Priya Nair", "2 min", "Quill's merge looks right to me."],
  ] as const
).map(([by, age, text], index) =>
  message(`earlier-${String(index)}`, by, age, text),
);

const replies = [firstReply, ownReply];

const specimens: Record<ThreadState, readonly CommentRoot[]> = {
  Empty: [],
  "One comment": [root],
  Replies: [{ ...root, replies }],
  Editing: [{ ...root, replies }],
  Edited: [
    {
      ...root,
      replies: [
        firstReply,
        {
          ...ownReply,
          edited: "12 min ago",
          text: "Thanks, that settles it for now.",
        },
      ],
    },
  ],
  Deleted: [{ ...root, deleted: true, replies }],
  "12 replies": [{ ...root, replies: [...replies, ...more] }],
  "Worst case": [
    {
      ...root,
      text: "Does the merged rule keep the student discount? Überweisung an Müller GmbH over $1,240,000.00 is still open, 請求書の確認 is not done, and the 99+ coupons that were retired last month may still apply to some yearly plans, so please check line 3 and line 4 before anyone merges anything else into it.",
      replies: [
        {
          ...firstReply,
          text: "Mail elena.ortiz.finance.operations.reconciliation-release-coordination@rowanfield.example about the Überweisung an Müller GmbH.",
        },
        { ...ownReply, text: "請求書の確認 is done. $1,240,000.00 settled." },
      ],
    },
  ],
};

function useComments(initial: ThreadState) {
  const [comments, setComments] = useState<readonly CommentRoot[]>(
    specimens[initial],
  );
  const nextId = useRef(0);

  function send({ text, replyToId, mentions }: CommentSend) {
    const id = `sent-${String(++nextId.current)}`;
    const added = { id, author: me, age: "now", text, mentions };
    setComments((previous) =>
      replyToId
        ? previous.map((comment) =>
            comment.id === replyToId
              ? { ...comment, replies: [...(comment.replies ?? []), added] }
              : comment,
          )
        : [...previous, added],
    );
    return id;
  }

  function update(id: string, patch: Partial<CommentMessage>) {
    setComments((previous) =>
      previous.map((comment) =>
        comment.id === id
          ? { ...comment, ...patch }
          : {
              ...comment,
              replies: comment.replies?.map((reply) =>
                reply.id === id ? { ...reply, ...patch } : reply,
              ),
            },
      ),
    );
  }

  return {
    comments,
    viewerId: me.id,
    mentionNames,
    members,
    onSend: send,
    onEdit(
      id: string,
      text: string,
      metadata?: Parameters<NonNullable<CommentThreadProps["onEdit"]>>[2],
    ) {
      update(id, { text, mentions: metadata?.mentions, edited: "just now" });
    },
    onDelete(id: string) {
      setComments((previous) =>
        previous.flatMap<CommentRoot>((root) => {
          if (root.id === id)
            return root.replies?.length
              ? [{ ...root, text: "", deleted: true, mentions: undefined }]
              : [];
          const replies = root.replies?.filter((reply) => reply.id !== id);
          return root.deleted && !replies?.length ? [] : [{ ...root, replies }];
        }),
      );
    },
    onRemoveText(id: string) {
      update(id, {
        text: "",
        mentions: undefined,
        removedText: { by: "Elena", on: "Nov 19" },
      });
    },
  };
}

function FlatStory({ initial }: { initial: ThreadState }) {
  const model = useComments(initial);
  return (
    <CommentThread
      {...model}
      defaultEditingId={initial === "Editing" ? ownReply.id : undefined}
    />
  );
}

function FlatSelector({ initial }: { initial: ThreadState }) {
  const [state, setState] = useState(initial);
  return (
    <div className={styles.story}>
      <div className={styles.selector}>
        <span aria-hidden="true">State</span>
        <SegmentedControl
          aria-label="Thread state"
          value={state}
          onValueChange={(value) => {
            const selected = states.find((option) => option === value);
            if (selected) setState(selected);
          }}
        >
          {states.map((label) => (
            <SegmentedControlItem key={label} value={label}>
              {label}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
      </div>
      <div className={styles.stage}>
        <FlatStory key={state} initial={state} />
      </div>
    </div>
  );
}

function Stage({ children }: { children: ReactNode }) {
  return (
    <div className={styles.stageCompact}>
      <div className={styles.stage}>{children}</div>
    </div>
  );
}

const tileTones = {
  1: "tint-1",
  2: "tint-2",
  3: "tint-3",
} satisfies Record<number, TileProps["tone"]>;

function AgentTile({ name }: { name: string }) {
  return (
    <Tile
      letter={name.slice(0, 1)}
      tone={tileTones[agent(name)?.tint ?? 1]}
      size="md"
    />
  );
}

function taskContext(key: string) {
  const task = world.tasks.find((task) => task.key === key);
  if (!task)
    throw new Error("The comment context requires a task in the sample cast");
  return task;
}

function file(name: string) {
  const record = world.files.find((item) => item.name === name);
  if (!record)
    throw new Error("The anchored thread requires a file in the sample cast");
  return record;
}

const pricingSheet = file("pricing-sheet.csv");

const task = {
  discounts: taskContext("T-44"),
  refunds: taskContext("T-41"),
  invoice: taskContext("T-38"),
};

function FoldedTask({
  context,
  initial,
  count,
  participants,
  summary,
}: {
  context: (typeof task)[keyof typeof task];
  initial: ThreadState;
  count: number;
  participants?: readonly string[];
  summary?: string;
}) {
  const model = useComments(initial);
  const currentCount = model.comments.reduce(
    (total, comment) => total + 1 + (comment.replies?.length ?? 0),
    0,
  );
  const initialCount = specimens[initial].reduce(
    (total, comment: CommentRoot) => total + 1 + (comment.replies?.length ?? 0),
    0,
  );

  return (
    <CommentThreadDisclosure
      marker={<AgentTile name={context.agent} />}
      title={context.title}
      detail={
        <span className={styles.objectDetail}>
          <span>{context.key}</span> · {context.agent}
        </span>
      }
      count={count + currentCount - initialCount}
      participants={participants?.map(author) ?? (currentCount > 0 ? [me] : [])}
      participantSummary={summary ?? (currentCount > 0 ? "you" : undefined)}
    >
      <CommentThread variant="embedded" {...model} />
    </CommentThreadDisclosure>
  );
}

function AnchoredThread() {
  const model = useComments("Replies");
  return (
    <Stage>
      <CommentThread
        variant="anchored"
        {...model}
        anchor={
          <CommentThreadAnchor
            source={pricingSheet.name}
            version="v2"
            line="student,20%,all plans"
          />
        }
      />
    </Stage>
  );
}

function PhoneThread() {
  const model = useComments("Replies");
  return (
    <PhoneStoryShell
      tab="Spaces"
      push={{ back: "Tasks", title: task.discounts.key }}
    >
      <div className={styles.phone}>
        <CommentThread
          variant="phone"
          {...model}
          context={
            <div className={styles.phoneObject}>
              <AgentTile name={task.discounts.agent} />
              <span>
                <code>{task.discounts.key}</code> {task.discounts.title}
              </span>
            </div>
          }
        />
      </div>
    </PhoneStoryShell>
  );
}

const meta = {
  title: "Product/Comments/CommentThread",
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story, context) =>
      context.id.endsWith("--phone") ? (
        <div className={styles.view}>
          <Story />
        </div>
      ) : (
        <main className={styles.view}>
          <VisuallyHidden render={<h1 />}>Comment thread</VisuallyHidden>
          <Story />
        </main>
      ),
  ],
} satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

export const Empty: Story = { render: () => <FlatSelector initial="Empty" /> };
export const OneComment: Story = {
  render: () => <FlatSelector initial="One comment" />,
};
export const Replies: Story = {
  render: () => <FlatSelector initial="Replies" />,
};
export const Editing: Story = {
  render: () => <FlatSelector initial="Editing" />,
};
export const Edited: Story = {
  render: () => <FlatSelector initial="Edited" />,
};
export const Deleted: Story = {
  render: () => <FlatSelector initial="Deleted" />,
};
export const TwelveReplies: Story = {
  render: () => <FlatSelector initial="12 replies" />,
};
export const WorstCase: Story = {
  render: () => <FlatSelector initial="Worst case" />,
};

export const Folded: Story = {
  render: () => (
    <Stage>
      <Tray>
        <TrayHeader icon={ListChecks} heading={<h2>Tasks</h2>} />
        <Card>
          <div>
            <FoldedTask
              context={task.discounts}
              initial="Replies"
              count={3}
              participants={["Priya Nair", "Dana Brooks", "Elena Ortiz"]}
              summary="Priya, Dana and you"
            />
            <FoldedTask context={task.refunds} initial="Empty" count={0} />
            <FoldedTask
              context={task.invoice}
              initial="12 replies"
              count={100}
              participants={["Dana Brooks", "Priya Nair", "Miles Carter"]}
              summary="Dana, Priya, Miles and 2 more"
            />
          </div>
        </Card>
      </Tray>
    </Stage>
  ),
};

export const Anchored: Story = { render: () => <AnchoredThread /> };

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <PhoneThread />,
};

export const VersionAndNotice: Story = {
  render: () => (
    <Stage>
      <CommentThread
        viewerId={me.id}
        comments={[
          {
            ...ownReply,
            versionLabel: "on v2",
            sanitizationNotice: "1 secret removed before posting.",
          },
        ]}
      />
    </Stage>
  ),
};

export const LinkedEarlierReply: Story = {
  render: () => {
    const model = specimens["12 replies"];
    return (
      <Stage>
        <CommentThread comments={model} highlightedCommentId={firstReply.id} />
      </Stage>
    );
  },
};

export const LinkedInReader: Story = {
  render: () => (
    <Stage>
      <section className={styles.linkedReader} aria-label="Record discussion">
        <CommentThread
          comments={Array.from({ length: 35 }, (_, index) => ({
            ...ownReply,
            id: `reader-${String(index + 1)}`,
            text: `Plan sheet follow-up ${String(index + 1)}.`,
          }))}
          highlightedCommentId="reader-35"
        />
      </section>
    </Stage>
  ),
};

function PagedThread() {
  const [full, setFull] = useState(false);
  const comments = specimens.Replies;
  const all = [...comments, { ...ownReply, id: "follow-up" }];
  return (
    <Stage>
      <CommentThread
        comments={full ? all : comments}
        totalCount={4}
        onReadMore={
          full
            ? undefined
            : () => {
                setFull(true);
              }
        }
      />
    </Stage>
  );
}

export const Paged: Story = { render: () => <PagedThread /> };

function OwnerThread({ phone = false }: { phone?: boolean }) {
  const model = useComments("Replies");
  return (
    <Stage>
      <CommentThread
        variant={phone ? "phone" : "embedded"}
        {...model}
        recordLabel="T-44's result"
        readOnlyReason="This space is archived. You can read along."
        renderComposer={({ onSend, readOnlyReason }) =>
          onSend ? (
            <CommentComposer
              members={members}
              onSend={({ text }) => onSend(text)}
            />
          ) : readOnlyReason !== undefined ? (
            <ReadOnlyCommentComposer reason={readOnlyReason || undefined} />
          ) : null
        }
      />
    </Stage>
  );
}

type OwnerStep = "menu" | "confirm" | "removed";

function ownerStory(step: OwnerStep, phone = false): Story {
  return {
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
    render: () => <OwnerThread phone={phone} />,
    async play({ canvasElement }) {
      const scope = within(canvasElement.ownerDocument.body);
      await userEvent.click(
        scope.getByRole("button", {
          name: "More for \u2068Priya Nair\u2069’s comment",
        }),
      );
      const remove = await scope.findByText("Remove text…");
      if (step === "menu") return;
      await userEvent.click(remove);
      const confirm = await scope.findByRole("alertdialog", {
        name: "Remove this comment's text?",
      });
      if (step !== "removed") return;
      await userEvent.click(
        within(confirm).getByRole("button", { name: "Remove text" }),
      );
      await scope.findByText(
        (_, element) =>
          element?.tagName === "P" &&
          element.textContent === "removed by Elena · Nov 19",
      );
    },
  };
}

export const OwnerMenu = ownerStory("menu");
export const OwnerMenuOnPhone = ownerStory("menu", true);
export const OwnerConfirmation = ownerStory("confirm");
export const OwnerConfirmationOnPhone = ownerStory("confirm", true);
export const OwnerRemoved = ownerStory("removed");

async function openMenuItem(
  container: HTMLElement,
  name: string | RegExp,
  triggerIndex = 0,
): Promise<HTMLElement> {
  const scope = within(container);
  const triggers = await scope.findAllByRole("button", {
    name: /More for .*’s comment/u,
  });
  const trigger =
    triggerIndex < 0 ? triggers.at(triggerIndex) : triggers[triggerIndex];
  if (!trigger) throw new Error("Comment menu trigger unavailable");
  await userEvent.click(trigger);
  return scope.findByRole("menuitem", { name });
}

export const DeleteConfirmation: Story = {
  render: () => <FlatSelector initial="Replies" />,
  async play({ canvasElement }) {
    const scope = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await openMenuItem(canvasElement.ownerDocument.body, "Delete", -1),
    );
    await waitFor(() =>
      scope.getByRole("alertdialog", { name: "Delete this comment?" }),
    );
  },
};

function ThreadDrafts() {
  const model = useComments("Replies");
  const [drafts, setDrafts] = useState<
    ReadonlyMap<string, CommentComposerDraft>
  >(() => new Map());
  return (
    <Stage>
      <CommentThread
        {...model}
        renderComposer={({
          replyTo,
          onSend,
          readOnlyReason,
          focusRef,
          onCancelReply,
        }) => {
          const key = replyTo?.id ?? "new-comment";
          const draft = drafts.get(key) ?? { text: "", mentions: [] };
          if (!onSend && !draft.text) {
            return readOnlyReason !== undefined ? (
              <ReadOnlyCommentComposer reason={readOnlyReason || undefined} />
            ) : null;
          }
          return (
            <CommentComposer
              key={key}
              members={members}
              draft={draft}
              onDraftChange={(next) => {
                setDrafts((current) => new Map(current).set(key, next));
              }}
              replyTo={replyTo?.author.name}
              onCancelReply={replyTo ? onCancelReply : undefined}
              textareaRef={focusRef}
              blocked={onSend ? undefined : (readOnlyReason ?? "")}
              onSend={
                onSend
                  ? ({ text, ...metadata }) => onSend(text, metadata)
                  : undefined
              }
            />
          );
        }}
      />
    </Stage>
  );
}

export const Drafts: Story = { render: () => <ThreadDrafts /> };

function noTransportStory(readOnlyReason?: string): Story {
  return {
    render: () => (
      <Stage>
        <CommentThread
          comments={specimens.Replies}
          readOnlyReason={readOnlyReason}
          renderComposer={({ onSend, readOnlyReason }) =>
            onSend ? (
              <CommentComposer
                members={members}
                defaultValue="Draft before the connection changed."
                onSend={({ text }) => onSend(text)}
              />
            ) : readOnlyReason !== undefined ? (
              <ReadOnlyCommentComposer reason={readOnlyReason || undefined} />
            ) : null
          }
        />
      </Stage>
    ),
    play({ canvasElement }) {
      const scope = within(canvasElement);
      if (
        scope.queryByRole("textbox") ||
        scope.queryByRole("button", { name: "Reply" })
      )
        throw new Error("Posting controls rendered without a send handler");
      const notice = scope.queryByText("Viewers can't comment.");
      if (Boolean(notice) !== (readOnlyReason !== undefined))
        throw new Error("Unexpected read-only notice");
    },
  };
}

export const NoTransportComposer = noTransportStory();
export const NoTransportReadOnly = noTransportStory("");

function AuthorActionsWithPostingLocked() {
  const model = useComments("Replies");
  return (
    <Stage>
      <CommentThread {...model} onSend={undefined} readOnlyReason="" />
    </Stage>
  );
}

export const AuthorActionsWithoutPosting: Story = {
  render: () => <AuthorActionsWithPostingLocked />,
  async play({ canvasElement }) {
    const scope = within(canvasElement.ownerDocument.body);
    await scope.findByText("Viewers can't comment.");
    if (scope.queryByRole("button", { name: /^(Reply|Post comment)$/u }))
      throw new Error("Posting actions rendered without a send handler");
    const editItem = await openMenuItem(
      canvasElement.ownerDocument.body,
      /^Edit$/u,
      -1,
    );
    await scope.findByRole("menuitem", { name: /^Delete$/u });
    if (scope.queryByRole("menuitem", { name: /^Reply$/u }))
      throw new Error("Reply rendered without a send handler");
    await userEvent.click(editItem);
    const field = await scope.findByRole("textbox", {
      name: "Edit your comment",
    });
    await userEvent.clear(field);
    await userEvent.type(field, "The plan sheet already uses that wording.");
    await userEvent.click(scope.getByRole("button", { name: "Save" }));
    await scope.findByText("The plan sheet already uses that wording.");
  },
};

function ModeratedComment() {
  const [comments, setComments] = useState<readonly CommentRoot[]>([
    { ...ownReply, text: "", removedText: { by: "Dana", on: "Nov 19" } },
  ]);
  return (
    <Stage>
      <CommentThread
        comments={comments}
        viewerId={me.id}
        onEdit={() => undefined}
        onDelete={(id) => {
          setComments((current) => current.filter((item) => item.id !== id));
        }}
      />
    </Stage>
  );
}

export const DeleteRemovedComment: Story = {
  render: () => <ModeratedComment />,
  async play({ canvasElement }) {
    const scope = within(canvasElement.ownerDocument.body);
    await scope.findByText(
      (_, element) =>
        element?.tagName === "P" &&
        element.textContent === "removed by Dana · Nov 19",
    );
    const deleteItem = await openMenuItem(
      canvasElement.ownerDocument.body,
      /^Delete$/u,
      0,
    );
    if (scope.queryByRole("menuitem", { name: "Edit" }))
      throw new Error("Removed text cannot be edited");
    await userEvent.click(deleteItem);
    await scope.findByRole("alertdialog", { name: "Delete this comment?" });
  },
};

function ErasedConfirmation({
  phone = false,
  readOnlyReason,
}: {
  phone?: boolean;
  readOnlyReason?: string;
}) {
  const [comments, setComments] = useState<readonly CommentRoot[]>([root]);
  return (
    <Stage>
      <CommentThread
        comments={comments}
        variant={phone ? "phone" : "flat"}
        viewerId={me.id}
        recordLabel="T-44's result"
        readOnlyReason={readOnlyReason}
        members={members}
        onSend={({ text }) => {
          const id = "after-removal";
          setComments((current) => [
            ...current,
            { id, author: me, age: "Now", text },
          ]);
          return id;
        }}
        onRemoveText={async (id) => {
          setComments((current) =>
            current.map((item) =>
              item.id === id
                ? {
                    ...item,
                    text: "",
                    removedText: { by: "Dana", on: "Nov 19" },
                  }
                : item,
            ),
          );
          await Promise.resolve();
          throw new Error("The text was removed elsewhere");
        }}
      />
    </Stage>
  );
}

export const ErasedConfirmationCloses: Story = {
  render: () => <ErasedConfirmation />,
  async play({ canvasElement }) {
    const scope = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      scope.getByRole("button", {
        name: "More for \u2068Priya Nair\u2069’s comment",
      }),
    );
    await userEvent.click(
      await scope.findByRole("menuitem", { name: "Remove text…" }),
    );
    const confirm = await scope.findByRole("alertdialog", {
      name: "Remove this comment's text?",
    });
    await within(confirm).findByText(root.text);
    await userEvent.click(
      within(confirm).getByRole("button", { name: /^Remove text$/u }),
    );
    await waitFor(() => {
      if (scope.queryByRole("alertdialog") || scope.queryByText(root.text))
        throw new Error("Confirmation still shows the erased record");
    });
    await scope.findByText(
      (_, element) =>
        element?.tagName === "P" &&
        element.textContent === "removed by Dana · Nov 19",
    );
  },
};

export const ErasedConfirmationOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <ErasedConfirmation phone />,
};

export const ErasedReadOnlyConfirmation: Story = {
  render: () => (
    <ErasedConfirmation
      phone
      readOnlyReason="This space is archived. You can read along."
    />
  ),
};

function OverlappingDecisions() {
  const first = { ...ownReply, id: "first", text: "First comment." };
  const second = { ...ownReply, id: "second", text: "Second comment." };
  const [comments, setComments] = useState<readonly CommentRoot[]>([
    first,
    second,
  ]);
  const pending = useRef<{
    resolve: () => void;
    reject: (error: Error) => void;
  }>(undefined);
  useEffect(() => {
    function settle(event: Event) {
      if (!(event instanceof CustomEvent)) return;
      if (event.detail === "resolve") pending.current?.resolve();
      if (event.detail === "reject")
        pending.current?.reject(new Error("Earlier request unavailable"));
    }
    window.addEventListener("comment-decision-response", settle);
    return () => {
      window.removeEventListener("comment-decision-response", settle);
    };
  }, []);

  return (
    <Stage>
      <Button
        type="button"
        disabled={comments.some(({ id }) => id === first.id)}
        onClick={() => {
          setComments([first, ...comments]);
        }}
      >
        Restore first comment
      </Button>
      <CommentThread
        comments={comments}
        viewerId={me.id}
        recordLabel="T-44's result"
        onDelete={(id) => {
          setComments((current) =>
            current.filter((comment) => comment.id !== id),
          );
          return new Promise<void>((resolve, reject) => {
            pending.current = { resolve, reject };
          });
        }}
      />
    </Stage>
  );
}

export const PendingDecisionInvalidation: Story = {
  render: () => <OverlappingDecisions />,
};

const arabicComments = [
  message("c1", "Priya Nair", "35 min", rightToLeftThread.comment),
  message("c2", "Dana Brooks", "30 min", rightToLeftThread.reply),
];

function ArabicThread() {
  const [first, ...replies] = arabicComments;
  if (!first) throw new Error("The Arabic thread needs a first comment");
  return (
    <Stage>
      <Card>
        <CommentThread
          comments={[{ ...first, replies }]}
          viewerId={me.id}
          mentionNames={mentionNames}
          members={members}
        />
      </Card>
    </Stage>
  );
}

export const RightToLeft: Story = {
  tags: ["rtl"],
  render: () => <ArabicThread />,
};

export const RightToLeftPhone: Story = {
  ...RightToLeft,
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
};

function WriteEndedThread() {
  const model = useComments("Replies");
  const [locked, setLocked] = useState(false);
  return (
    <Stage>
      <Button
        type="button"
        onClick={() => {
          setLocked((current) => !current);
        }}
      >
        {locked ? "Restore writing" : "Archive space"}
      </Button>
      <CommentThread
        {...model}
        onSend={locked ? undefined : model.onSend}
        onEdit={
          locked
            ? undefined
            : (id, text, metadata) => {
                model.onEdit(id, text, metadata);
              }
        }
        onDelete={
          locked
            ? undefined
            : (id) => {
                model.onDelete(id);
              }
        }
        readOnlyReason={
          locked ? "This space is archived. You can read along." : undefined
        }
      />
    </Stage>
  );
}

export const WriteEndedWithComposerDraft: Story = {
  render: () => <WriteEndedThread />,
  async play({ canvasElement }) {
    const scope = within(canvasElement);
    const field = await scope.findByRole<HTMLTextAreaElement>("textbox", {
      name: "Write a comment",
    });
    const draft = "Draft comment kept across archive.";
    await userEvent.click(field);
    await userEvent.paste(draft);
    await userEvent.click(scope.getByRole("button", { name: "Archive space" }));
    const lockedField = await scope.findByRole<HTMLTextAreaElement>("textbox", {
      name: "Write a comment",
    });
    if (lockedField.value !== draft)
      throw new Error("Composer draft vanished when writing ended");
    await scope.findByText("This space is archived. You can read along.");
    const post = scope.getByRole("button", { name: "Post comment" });
    if (!post.hasAttribute("aria-disabled") && !post.hasAttribute("disabled"))
      throw new Error("Post remained enabled when writing ended");
    await userEvent.click(
      scope.getByRole("button", { name: "Restore writing" }),
    );
    await userEvent.click(scope.getByRole("button", { name: "Post comment" }));
    await scope.findByText(draft);
  },
};

export const WriteEndedWithEditDraft: Story = {
  render: () => <WriteEndedThread />,
  async play({ canvasElement }) {
    const scope = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await openMenuItem(canvasElement.ownerDocument.body, /^Edit$/u, -1),
    );
    const field = await scope.findByRole<HTMLTextAreaElement>("textbox", {
      name: "Edit your comment",
    });
    const draft = "Edited text kept across archive.";
    await userEvent.clear(field);
    await userEvent.paste(draft);
    await userEvent.click(scope.getByRole("button", { name: "Archive space" }));
    const lockedField = await scope.findByRole<HTMLTextAreaElement>("textbox", {
      name: "Edit your comment",
    });
    if (lockedField.value !== draft)
      throw new Error("Comment edit vanished when writing ended");
    const form = lockedField.closest("form");
    if (!form) throw new Error("Comment edit form missing");
    await within(form).findByText(
      "This space is archived. You can read along.",
    );
    const save = within(form).getByRole("button", { name: "Save" });
    if (!save.hasAttribute("aria-disabled") && !save.hasAttribute("disabled"))
      throw new Error("Save remained enabled when writing ended");
    await userEvent.click(
      scope.getByRole("button", { name: "Restore writing" }),
    );
    await userEvent.click(scope.getByRole("button", { name: "Save" }));
    await scope.findByText(draft);
  },
};
