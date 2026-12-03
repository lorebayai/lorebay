import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  BookOpen,
  ChevronLeft,
  House,
  Inbox,
  Layers,
  Newspaper,
  UserRound,
} from "lucide-react";
import { useState } from "react";
import { AppShell } from "../../blocks/shell/app-shell";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Tile } from "../../primitives/tile";
import type { TokenInputValue } from "../../primitives/token-input";
import {
  acceptedDraft,
  draftStart,
  KeyboardHelp,
  MentionComposer,
  phoneGlobals,
  typeMention,
  worstPerson,
  worstSpace,
  type MentionExclusion,
  type MentionPerson,
} from "../../primitives/token-input/token-input.examples";
import appShellStage from "../../blocks/shell/app-shell/app-shell-stories.module.css";
import styles from "../../primitives/token-input/token-input.stories.module.css";
import { Tray, TrayHeader } from "../../primitives/tray";
import {
  CommentThread,
  type CommentRoot,
  type CommentSend,
} from "../comments/comment-thread";
import { StatusLabel } from "../shared/status-label";
import { world } from "../story-data/world";

const meta = { title: "Product/Compositions/TokenInput" } satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

const entry = world.knowledge.find((item) => item.title === "Refund policy");
const ops = world.spaces.find((space) => space.id === entry?.space);
const entryTitle = entry?.title ?? "Refund policy";
const people = ["miles", "dana", "priya", "alex"].flatMap((id) => {
  const person = world.people.find((item) => item.id === id);
  return person ? [person] : [];
});
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const exclusions: MentionExclusion[] = world.agents.map((agent) => ({
  name: agent.name,
  content: (
    <>
      <Tile letter={agent.name.charAt(0)} tone={tones[agent.tint]} size="sm" />
      <span>
        <b>{agent.name}</b> is an agent. Comments never go to agents.
      </span>
    </>
  ),
}));
const phoneTabs = [
  { id: "home", label: "Home", icon: House },
  { id: "inbox", label: "Inbox", icon: Inbox, count: 3 },
  { id: "feed", label: "Feed", icon: Newspaper },
  { id: "spaces", label: "Spaces", icon: Layers, current: true },
  { id: "me", label: "Me", icon: UserRound },
];

function RefundComments({
  phone = false,
  worst = false,
  defaultValue,
}: {
  phone?: boolean;
  worst?: boolean;
  defaultValue?: TokenInputValue;
}) {
  const [inEntry, setInEntry] = useState(true);
  const space = worst ? worstSpace : (ops?.name ?? "Customer research");
  const miles = { id: "miles", name: worst ? worstPerson : "Miles Carter" };
  const dana = { id: "dana", name: "Dana Brooks" };
  const [comments, setComments] = useState<CommentRoot[]>(() => [
    {
      id: "refund-cap",
      author: miles,
      age: "1 h",
      text: "Does the $500 cap cover partial refunds too?",
    },
    {
      id: "dana-reply",
      author: dana,
      age: "40 min",
      text: `@${miles.name} yes, any refund over $500 needs one of us.`,
    },
  ]);
  const members: MentionPerson[] = people.map((person) => ({
    value: person.id,
    label: person.id === miles.id ? miles.name : person.name,
  }));

  function post({ text, replyToId }: CommentSend) {
    const id = crypto.randomUUID();
    const message = {
      id,
      author: { id: "elena", name: world.me.person },
      age: "now",
      text,
    };
    setComments((current) =>
      replyToId
        ? current.map((root) =>
            root.id === replyToId
              ? { ...root, replies: [...(root.replies ?? []), message] }
              : root,
          )
        : [...current, message],
    );
    return id;
  }

  const status = <StatusLabel object="knowledge" state="to-review" />;
  const byline = (
    <>
      Knowledge · {space} · by {entry?.by ?? "Harbor"}
    </>
  );
  const count = comments.reduce(
    (total, comment) => total + 1 + (comment.replies?.length ?? 0),
    0,
  );
  const thread = (
    <CommentThread
      variant={phone ? "phone" : "embedded"}
      comments={comments}
      viewerId="elena"
      mentionNames={members.map(({ label }) => label)}
      onSend={post}
      context={
        phone ? (
          <header className={styles.phoneHeading}>
            <Tile icon={BookOpen} size="phone" />
            <div className={styles.phoneIdentity}>
              <h1>{entryTitle}</h1>
              <small>{byline}</small>
            </div>
            {status}
          </header>
        ) : (
          <>
            <div className={styles.entry}>
              <p>
                Harbor asks before any refund over $500, and waits for Dana or
                Miles to answer.
              </p>
              <small>
                {byline} · {entry?.updated ?? "2 h"}
              </small>
            </div>
            <p className={styles.shortcut}>{count} comments</p>
          </>
        )
      }
      renderComposer={({ onSend, focusRef, onCancelReply, replyTo }) => (
        <MentionComposer
          people={members}
          exclusions={exclusions}
          space={space}
          phone={phone}
          defaultValue={defaultValue}
          avatar={
            phone ? undefined : (
              <Avatar size="sm" aria-hidden="true">
                <AvatarFallback>{world.me.initial}</AvatarFallback>
              </Avatar>
            )
          }
          reply={
            replyTo && (
              <div className={styles.reply}>
                Replying to {replyTo.author.name}
                <Button variant="ghost" size="sm" onClick={onCancelReply}>
                  Cancel reply
                </Button>
              </div>
            )
          }
          focusRef={focusRef}
          onSend={onSend}
        />
      )}
    />
  );

  if (phone) {
    return (
      <div className={styles.phoneStage}>
        <AppShell
          className={appShellStage.stage}
          areas={[]}
          phoneTabs={phoneTabs}
          breadcrumb={null}
          phoneIdentity={() => (inEntry ? null : <h1>Knowledge</h1>)}
          search={() => null}
          back={
            inEntry && (
              <Button
                variant="ghost"
                leadingIcon={ChevronLeft}
                onClick={() => {
                  setInEntry(false);
                }}
              >
                Knowledge
              </Button>
            )
          }
        >
          {inEntry ? (
            <div className={styles.phoneThread}>{thread}</div>
          ) : (
            <Button
              variant="ghost"
              onClick={() => {
                setInEntry(true);
              }}
            >
              {entryTitle}
            </Button>
          )}
        </AppShell>
      </div>
    );
  }

  return (
    <main className={styles.stage}>
      <Tray>
        <TrayHeader
          icon={BookOpen}
          heading={<h1>{entryTitle}</h1>}
          actions={status}
        />
        <Card>{thread}</Card>
      </Tray>
      <KeyboardHelp />
    </main>
  );
}

export const Empty: Story = { render: () => <RefundComments /> };
export const Mention: Story = {
  render: () => <RefundComments />,
  play: typeMention("", draftStart),
};
export const Filtered: Story = {
  render: () => <RefundComments />,
  play: typeMention("da", draftStart),
};
export const Agent: Story = {
  render: () => <RefundComments />,
  play: typeMention("harb"),
};
export const NoMatches: Story = {
  render: () => <RefundComments />,
  play: typeMention("zed"),
};
export const Pill: Story = {
  render: () => <RefundComments defaultValue={acceptedDraft} />,
};
export const WorstCase: Story = {
  render: () => <RefundComments worst />,
  play: typeMention("", draftStart),
};
export const OpenOnPhone: Story = {
  globals: phoneGlobals,
  render: () => <RefundComments phone />,
  play: typeMention("", draftStart),
};
export const PhoneWorstCase: Story = {
  globals: phoneGlobals,
  render: () => <RefundComments phone worst />,
  play: typeMention("", draftStart),
};
