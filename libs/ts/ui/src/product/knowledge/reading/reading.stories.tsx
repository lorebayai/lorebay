import type { Meta, StoryObj } from "@storybook/react-vite";
import { world } from "../../story-data/world";
import {
  approvedBy,
  daily,
  enlargedFrame,
  entry,
  LibraryDemo,
  longSummary,
  longWord,
  narrowFrame,
  narrowOptions,
  narrowViewport,
  reference,
  sharedFrame,
  writtenBy,
} from "../library.story-harness";
import { Image, Sheet, X } from "lucide-react";
import { IconButton } from "../../../primitives/icon-button";
import { EntryAttachments } from "./attachments";
import { EntryMenu, Reading, type ReadingProps } from "./reading";

const meta = {
  title: "Product/Knowledge/Reading",
  component: Reading,
  decorators: [
    (Story, context) => (
      <div
        style={{
          background: "var(--color-surface)",
          color: "var(--color-on-surface)",
        }}
      >
        {sharedFrame(Story, context)}
      </div>
    ),
  ],
} satisfies Meta<typeof Reading>;
export default meta;

type Story = StoryObj<typeof meta>;
const body =
  "Crew includes up to 20 users. Phone support is on Crew and Fleet.\n\n## Users\n\nCrew starts at 1 user.\n\n## Support\n\nSee [Vendor list](entry:vendor-list).\n\n## Renewal\n\nUse the date on the approval.";

const args: ReadingProps = {
  id: "crew-plan-limits",
  hue: "contracts",
  summary: entry.title,
  body,
  byline: {
    approver: approvedBy,
    provenance: [
      { ...writtenBy, label: "Written by" },
      { ...approvedBy, label: "Approved by" },
    ],
  },
  entries: {
    "vendor-list": {
      href: `/${world.org.slug}/${reference.space}/knowledge/${reference.path}`,
      title: reference.title,
    },
  },
  outgoing: [{ name: reference.title, entryId: "vendor-list" }],
  backlinks: [],
  onEntry: () => undefined,
  onAddress: () => false,
};

export const Reference: Story = {
  args,
  render: (props) => (
    <LibraryDemo
      render={(_, open) => (
        <>
          <h2>{entry.title}</h2>
          <Reading
            {...props}
            attachments={props.attachments?.map((attachment) => ({
              ...attachment,
              onOpen: () => {
                open(attachment.name);
              },
            }))}
            menu={
              props.phone && (
                <EntryMenu
                  name={entry.title}
                  phone
                  canEdit
                  activity
                  onAction={open}
                />
              )
            }
            fix={
              props.fix && {
                ...props.fix,
                onFix: () => {
                  open(props.fix?.action ?? "");
                },
              }
            }
            byline={{
              ...props.byline,
              activity: {
                counts: daily,
                readsInTasks: 8,
                onOpen: () => {
                  open("Agent reads");
                },
              },
            }}
            onEntry={open}
            onAddress={(href) => {
              open(href);
              return true;
            }}
          />
        </>
      )}
    />
  ),
};

export const WaitingRule: Story = {
  ...Reference,
  args: { ...args, rule: true, changeWaiting: true },
};

export const WaitingReview: Story = {
  ...Reference,
  args: {
    ...args,
    changeWaiting: true,
    changeLink: { label: "Review", href: "#change" },
  },
};

export const WaitingSender: Story = {
  ...Reference,
  args: {
    ...args,
    changeWaiting: true,
    changeWaitingActor: {
      name: "Quill",
      type: "agent",
    },
    changeLink: { label: "See your change", href: "#change", variant: "quiet" },
  },
};

export const BrokenLinks: Story = {
  ...Reference,
  args: {
    ...args,
    outgoing: [
      ...args.outgoing,
      { name: "Old press kit" },
      { name: "Fall event page" },
    ],
    fix: { text: "2 links broken", action: "Edit the links" },
  },
};

export const BrokenLinkCount: Story = {
  ...Reference,
  args: {
    ...args,
    body: world.knowledge
      .filter(({ path }) => path !== entry.path)
      .slice(0, 2)
      .map(
        ({ title, path }) => `See [${title}](entry:${path}) for the handoff.`,
      )
      .join("\n\n"),
    entries: {},
    outgoing: [],
    backlinks: [],
    brokenLinkCount: 2,
  },
};

export const ReviewDatePassed: Story = {
  ...Reference,
  args: {
    ...args,
    fix: { text: "Review date passed · Nov 1", action: "Still right" },
  },
};

export const WithAttachment: Story = {
  ...Reference,
  args: {
    ...args,
    attachments: [
      {
        name: "Rowanfield logo",
        icon: Image,
        by: "Alex Novak",
        date: "Nov 2",
        onOpen: () => undefined,
      },
    ],
  },
};

export const AttachmentsWithRemove: Story = {
  ...Reference,
  render: () => (
    <EntryAttachments
      attachments={[
        "Rowanfield logo",
        "rowanfield-weekend-crew-rota-and-on-call-cover-november-final-v3.csv",
      ].map((name, index) => ({
        name,
        icon: index === 0 ? Image : Sheet,
        ...(index === 0 && { by: "Alex Novak", date: "Nov 2" }),
        control: <IconButton icon={X} size="touch" label={`Remove ${name}`} />,
      }))}
    />
  ),
  parameters: narrowOptions,
  globals: narrowViewport,
  decorators: [narrowFrame],
};

export const WorstCase: Story = {
  ...BrokenLinks,
  args: {
    ...BrokenLinks.args,
    phone: true,
    summary: longSummary,
    body: `${body}\n\n${longWord}`,
  },
  parameters: narrowOptions,
  globals: narrowViewport,
  decorators: [narrowFrame, enlargedFrame],
};

export const LongContentsPhone: Story = {
  ...Reference,
  args: {
    ...args,
    phone: true,
    body: [body, ...world.knowledge.map(({ title }) => `## ${title}`)].join(
      "\n\n",
    ),
  },
  parameters: narrowOptions,
  globals: narrowViewport,
  decorators: [narrowFrame],
};

export const DraftOfMine: Story = {
  ...Reference,
  args: {
    ...args,
    onResumeDraft: () => undefined,
    usedByTasks: 14,
  },
};
