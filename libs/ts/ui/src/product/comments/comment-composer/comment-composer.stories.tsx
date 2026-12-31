"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { MessageSquare } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { useOverflowProps } from "../../../styles/overflow";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { member, world } from "../../story-data/world";
import {
  CommentComposer,
  type CommentComposerDraft,
  type CommentComposerProps,
} from "./comment-composer";
import styles from "./comment-composer-stories.module.css";

const people = world.people
  .filter(({ id }) => id !== "elena")
  .map(({ id }) => {
    const record = member(id);
    if (!record)
      throw new Error(
        "Mention suggestions require organization memberships in the sample cast",
      );
    return record;
  });
const typing = "Checked line 3: it keeps the student discount.";
const told = "@Dana see line 3 of the merged rule.";
const worstMembers = [
  ...people.map((person) => ({
    ...person,
    role: person.role === "Admin" ? "Admin" : "Contributor",
  })),
  { id: "dana-k", name: "Dana Kovačević", role: "Contributor" },
  { id: "dana-o", name: "Dana Brooks", role: "Admin" },
  { id: "aj", name: "A.J. Rivera", role: "Contributor" },
  {
    id: "mina-west",
    name: "Mina Torres",
    role: "Contributor",
    detail: "West office",
  },
  {
    id: "mina-east",
    name: "Mina Torres",
    role: "Contributor",
    detail: "East office",
  },
  { id: "nico-a", name: "Nico Ellis", role: "Viewer" },
  { id: "nico-b", name: "Nico Ellis", role: "Viewer" },
  {
    id: "maks",
    name: "Maksymilian-Konstantyn Müller-Wojciechowski de la Vega",
    role: "Contributor",
  },
];
const worstText = Array.from(
  { length: 8 },
  (_, index) =>
    `${String(index + 1)}. @Priya Müller GmbH: Q4 pricing reconciliation and partner discounts.`,
).join("\n");

type StoryComment = { by: string; age: string; text: string };

function Comments({ comments }: { comments: readonly StoryComment[] }) {
  return (
    <ul
      className={styles.comments}
      aria-label="Comments"
      {...useOverflowProps()}
    >
      {comments.map(({ by, age, text }, index) => (
        <li
          className={styles.comment}
          data-new={age === "now" ? "" : undefined}
          key={index}
        >
          <Avatar size="sm" aria-hidden="true">
            <AvatarFallback>{by[0]}</AvatarFallback>
          </Avatar>
          <div>
            <div className={styles.byline}>
              <b>{by}</b>
              <span>{age}</span>
            </div>
            <p className={styles.text}>
              {text
                .split(/(@(?:Dana|Priya|Miles|Alex)\b)/u)
                .map((part, index) =>
                  index % 2 ? (
                    <b key={index} className={styles.mention}>
                      {part}
                    </b>
                  ) : (
                    part
                  ),
                )}
            </p>
          </div>
        </li>
      ))}
    </ul>
  );
}

function Inline({ children }: { children: ReactNode }) {
  return (
    <div className={styles.stage}>
      <Tray>
        <TrayHeader heading="Comments" icon={MessageSquare} />
        <Card className={styles.card}>{children}</Card>
      </Tray>
    </div>
  );
}

function Specimen({
  onSend,
  initialComment,
  replyTo: initialReplyTo,
  ...props
}: Omit<CommentComposerProps, "onSend"> & {
  onSend?: CommentComposerProps["onSend"];
  initialComment?: string;
}) {
  const [comments, setComments] = useState<readonly StoryComment[]>(() => [
    ...world.comments.slice(0, 2),
    ...(initialComment
      ? [{ by: world.me.person, age: "now", text: initialComment }]
      : []),
  ]);
  const [replyTo, setReplyTo] = useState(initialReplyTo);
  const content = (
    <>
      <Comments comments={comments} />
      <CommentComposer
        {...props}
        replyTo={replyTo}
        onCancelReply={() => {
          setReplyTo(undefined);
        }}
        onSend={
          onSend ??
          (async ({ text }) => {
            await new Promise((resolve) => window.setTimeout(resolve, 700));
            setComments((current) => [
              ...current,
              { by: world.me.person, age: "now", text },
            ]);
            setReplyTo(undefined);
          })
        }
      />
    </>
  );

  return props.variant === "docked" ? (
    <PhoneStoryShell tab="Spaces" push={{ back: "Tasks", title: "T-44" }}>
      <div className={styles.phone}>{content}</div>
    </PhoneStoryShell>
  ) : (
    <Inline>{content}</Inline>
  );
}

const meta = {
  title: "Product/Comments/CommentComposer",
  component: Specimen,
  parameters: { layout: "fullscreen" },
  args: { members: people },
  decorators: [
    (Story, context) =>
      context.args.variant === "docked" ? (
        <div className={styles.view}>
          <Story />
        </div>
      ) : (
        <main className={styles.view}>
          <VisuallyHidden render={<h1 />}>Comment composer</VisuallyHidden>
          <Story />
        </main>
      ),
  ],
} satisfies Meta<typeof Specimen>;

export default meta;
type Story = StoryObj<typeof meta>;
const phoneGlobals = { viewport: { value: "phone", isRotated: false } };
const firstAuthor = world.comments[0]?.by;

function openMentionAtEnd(canvasElement: HTMLElement) {
  const field = within(canvasElement).getByRole<HTMLTextAreaElement>(
    "textbox",
    { name: "Write a comment" },
  );
  field.focus({ preventScroll: true });
  field.setSelectionRange(field.value.length, field.value.length);
  field.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  field.click();
}

const openMenu: NonNullable<Story["play"]> = async ({ canvasElement }) => {
  openMentionAtEnd(canvasElement);
  await waitFor(() =>
    within(canvasElement).getByRole("listbox", { name: "People to tell" }),
  );
};

const startSending: NonNullable<Story["play"]> = async ({ canvasElement }) => {
  const scope = within(canvasElement);
  scope.getByRole("button", { name: "Post comment" }).click();
  await waitFor(() => scope.getByRole("button", { name: "Sending" }));
};

const keepSending = () => new Promise<void>(() => {});
const menuText = "Checked line 3. @";

export const Empty: Story = {};
export const Typing: Story = { args: { defaultValue: typing } };
export const MentionMenu: Story = {
  args: { defaultValue: menuText },
  play: openMenu,
};
export const Recipient: Story = { args: { defaultValue: told } };
export const Sending: Story = {
  args: { defaultValue: told, onSend: keepSending },
  play: startSending,
};
export const Viewer: Story = { args: { viewer: true } };
export const SecondarySubmit: Story = {
  args: { defaultValue: typing, submitVariant: "secondary" },
};

export const Reply: Story = { args: { replyTo: firstAuthor } };

export const Phone: Story = {
  args: { variant: "docked" },
  globals: phoneGlobals,
};
export const TypingOnPhone: Story = {
  ...Phone,
  args: { ...Phone.args, defaultValue: typing },
};
export const OpenOnPhone: Story = {
  ...Phone,
  args: { ...Phone.args, defaultValue: menuText },
  play: openMenu,
};
export const RecipientOnPhone: Story = {
  ...Phone,
  args: { ...Phone.args, defaultValue: told },
};
export const SendingOnPhone: Story = {
  ...Phone,
  args: { ...Phone.args, defaultValue: told, onSend: keepSending },
  play: startSending,
};
export const SecondarySubmitOnPhone: Story = {
  ...Phone,
  args: { ...Phone.args, defaultValue: typing, submitVariant: "secondary" },
};
export const ViewerOnPhone: Story = {
  ...Phone,
  args: { ...Phone.args, viewer: true },
};
export const ReplyOnPhone: Story = {
  ...Phone,
  args: { ...Phone.args, replyTo: firstAuthor },
};

export const NoMatches: Story = {
  args: { defaultValue: `${menuText}Zelda` },
  play: async ({ canvasElement }) => {
    openMentionAtEnd(canvasElement);
    await waitFor(() =>
      within(canvasElement).getByText(
        (_, element) =>
          element?.textContent === "No one named “Zelda”" &&
          !Array.from(element.children).some(
            (child) => child.textContent === "No one named “Zelda”",
          ),
      ),
    );
  },
};

export const WorstCase: Story = {
  ...Phone,
  args: {
    ...Phone.args,
    defaultValue: `${worstText}\n@`,
    members: worstMembers,
  },
  play: openMenu,
};

export const Sent: Story = { args: { initialComment: told } };

export const Archived: Story = {
  args: { readOnlyReason: "This space is archived. You can read along." },
};

export const Failed: Story = {
  args: {
    defaultValue: typing,
    onSend: async () => {
      await Promise.resolve();
      throw new Error("Message unavailable");
    },
  },
  async play({ canvasElement }) {
    const scope = within(canvasElement);
    scope.getByRole("button", { name: "Post comment" }).click();
    await scope.findByRole("button", { name: "Try again" });
  },
};

export const NoAnswer: Story = {
  args: { defaultValue: typing, outcome: { kind: "unknown" } },
};

export const LengthRefusal: Story = {
  args: { defaultValue: (typing + " ").repeat(150) },
  async play({ canvasElement }) {
    const scope = within(canvasElement);
    scope.getByRole("button", { name: "Post comment" }).click();
    await scope.findByText(/A comment holds up to 5,000 characters/u, {
      selector: '[data-tone="danger"] *',
    });
  },
};

export const ResolvedMention: Story = {
  args: {
    draft: { text: told, mentions: [{ id: "dana", start: 0, end: 5 }] },
  },
};

export const EditMention: Story = {
  args: {
    purpose: "edit",
    previousRecipientIds: ["priya"],
    draft: {
      text: "@Priya @Dana see line 3 of the merged rule.",
      mentions: [
        { id: "priya", start: 0, end: 6 },
        { id: "dana", start: 7, end: 12 },
      ],
    },
  },
};

function ControlledPendingComposer() {
  const [draft, setDraft] = useState<CommentComposerDraft>({
    text: "@Dana Please check this.",
    mentions: [{ id: "dana", start: 0, end: 5 }],
  });
  const [finish, setFinish] = useState<() => void>();
  return (
    <Inline>
      <CommentComposer
        members={people}
        draft={{
          text: draft.text,
          mentions: draft.mentions.map((mention) => ({ ...mention })),
        }}
        onDraftChange={setDraft}
        onSend={() =>
          new Promise<void>((resolve) => {
            setFinish(() => resolve);
          })
        }
      />
      <Button
        onClick={() => {
          setDraft({ text: "A newer draft.", mentions: [] });
        }}
      >
        Replace draft
      </Button>
      <Button
        disabled={!finish}
        onClick={() => {
          finish?.();
          setFinish(undefined);
        }}
      >
        Finish send
      </Button>
    </Inline>
  );
}

export const ControlledWhilePending: Story = {
  render: () => <ControlledPendingComposer />,
  async play({ canvasElement }) {
    const scope = within(canvasElement);
    scope.getByRole("button", { name: "Post comment" }).click();
    await scope.findByRole("button", { name: "Sending" });
    scope.getByRole("button", { name: "Replace draft" }).click();
    await waitFor(() => {
      if (
        scope.getByRole<HTMLTextAreaElement>("textbox").value !==
        "A newer draft."
      )
        throw new Error("New draft has yet to arrive");
    });
    scope.getByRole("button", { name: "Finish send" }).click();
    await scope.findByText("Comment sent.");
    if (
      scope.getByRole<HTMLTextAreaElement>("textbox").value !== "A newer draft."
    )
      throw new Error("An earlier post cleared the newer draft");
  },
};

export const EquivalentDraftWhilePending: Story = {
  render: () => <ControlledPendingComposer />,
  async play({ canvasElement }) {
    const scope = within(canvasElement);
    const field = scope.getByRole<HTMLTextAreaElement>("textbox");
    const original = field.value;
    await scope.findByText(
      (_, element) =>
        element?.textContent === "Dana will be told" &&
        !Array.from(element.children).some(
          (child) => child.textContent === "Dana will be told",
        ),
    );
    await userEvent.click(scope.getByRole("button", { name: "Post comment" }));
    await scope.findByRole("button", { name: "Sending" });
    if (field.value !== original)
      throw new Error("The pending parent render changed the draft");
    await userEvent.click(scope.getByRole("button", { name: "Finish send" }));
    await scope.findByText("Comment sent.");
    if (field.value)
      throw new Error("The accepted draft was left in the field");
  },
};

function StandaloneScroll() {
  return (
    <div className={styles.standalone} {...useOverflowProps()}>
      <Comments comments={[...world.comments, ...world.comments]} />
      <CommentComposer
        variant="docked"
        members={people}
        defaultValue={typing}
        onSend={() => undefined}
      />
    </div>
  );
}

export const StandaloneDocked: Story = {
  globals: phoneGlobals,
  render: () => <StandaloneScroll />,
};

export const AliasAndHandle: Story = {
  args: {
    members: [
      { id: "dana", name: "Dana Brooks", role: "Contributor" },
      {
        id: "imani",
        name: "Imani Reed",
        role: "Contributor",
        username: "dana",
      },
    ],
  },
};

async function editAcceptedMentionToLowercase(canvasElement: HTMLElement) {
  const canvas = within(canvasElement);
  const field = canvas.getByRole<HTMLTextAreaElement>("textbox", {
    name: "Write a comment",
  });
  await userEvent.click(field);
  await userEvent.type(field, "@Dana");
  openMentionAtEnd(canvasElement);
  const listbox = await canvas.findByRole("listbox", {
    name: "People to tell",
  });
  const option = await within(listbox).findByRole("option", {
    name: /Dana Brooks/u,
  });
  await userEvent.click(option);
  await expect(
    await canvas.findByText(
      (_, element) =>
        element?.tagName === "P" && element.textContent === "Dana will be told",
    ),
  ).toBeVisible();
  field.focus({ preventScroll: true });
  field.setSelectionRange(1, 2);
  await userEvent.keyboard("d");
}

export const EditedMentionMatchesUsername: Story = {
  args: {
    members: [
      { id: "dana", name: "Dana Brooks", role: "Contributor" },
      {
        id: "imani",
        name: "Imani Reed",
        role: "Contributor",
        username: "dana",
      },
    ],
  },
  async play({ canvas, canvasElement }) {
    await editAcceptedMentionToLowercase(canvasElement);
    await expect(
      await canvas.findByText(
        (_, element) =>
          element?.tagName === "P" &&
          element.textContent === "Imani will be told",
      ),
    ).toBeVisible();
  },
};

export const EditedMentionWithoutUsername: Story = {
  args: {
    members: [{ id: "dana", name: "Dana Brooks", role: "Contributor" }],
  },
  async play({ canvas, canvasElement }) {
    await editAcceptedMentionToLowercase(canvasElement);
    await expect(
      canvas.queryByText(
        (_, element) =>
          element?.tagName === "P" &&
          element.textContent.includes("will be told"),
      ),
    ).not.toBeInTheDocument();
  },
};

const pickedDanaDraft: CommentComposerDraft = {
  text: told,
  mentions: [{ id: "dana", start: 0, end: 5 }],
};

export const PeopleLoading: Story = {
  args: {
    members: undefined,
    draft: pickedDanaDraft,
  },
  async play({ canvas }) {
    await expect(
      canvas.getByRole("button", { name: "Loading people…" }),
    ).toHaveAttribute("aria-disabled", "true");
    await expect(canvas.getByText("Loading people…")).toBeVisible();
    await expect(canvas.queryByText(/will be told/u)).not.toBeInTheDocument();
  },
};

export const PeopleLoadingOnPhone: Story = {
  ...Phone,
  args: {
    ...Phone.args,
    members: undefined,
    draft: pickedDanaDraft,
  },
  play: PeopleLoading.play,
};

export const PeopleFailed: Story = {
  args: {
    members: undefined,
    membersFailed: true,
    draft: pickedDanaDraft,
    onRetryMembers: () => {},
  },
  async play({ canvas }) {
    await expect(
      canvas.getByText("Couldn’t load the people here."),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Try again" }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Post comment" }),
    ).toHaveAttribute("aria-disabled", "true");
  },
};

export const PeopleFailedOnPhone: Story = {
  ...Phone,
  args: {
    ...Phone.args,
    members: undefined,
    membersFailed: true,
    draft: pickedDanaDraft,
    onRetryMembers: () => {},
  },
  play: PeopleFailed.play,
};
