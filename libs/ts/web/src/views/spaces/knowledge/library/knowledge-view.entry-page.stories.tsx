import { Button } from "@lorebay/ui/button";
import { world } from "@lorebay/ui/story-data";
import { useState } from "react";
import { SampleAppFrame } from "../../../../sample/frame-search";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import { knowledgeSample } from "../../../../sample/knowledge";
import { requiredFixture } from "../../../../sample/required-fixture";
import { KnowledgeView } from "./knowledge-view";
import { entriesIn, type Entry as LibraryEntry, type Folder } from "./model";
import { sampleRouteAddress } from "../../../../sample/sample-destination";
import {
  SpaceStoryDestination,
  useSpaceStorySession,
} from "../../../../sample/space-story-route";
import { SpaceStorySession } from "../../../../sample/story-session";
import { expect, within } from "storybook/test";
import { routePath } from "../../../../routes";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import { sampleBases } from "../../../../sample/ways-in";
import { FrameWebBase } from "../../../../shell/app-frame";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { KnowledgeStory } from "../../../../sample/knowledge-story";
const meta = {
  title: "Spaces/Knowledge/Entry page/Library entry",
  component: KnowledgeStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof KnowledgeStory>;
export default meta;
type Story = StoryObj<typeof meta>;
function story(state: string, phone = false): Story {
  return {
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}
export const EntryPage: Story = { ...story("reference"), name: "Entry page" };
export const EntryPagePhone: Story = {
  ...story("reference", true),
  name: "Entry page on a phone",
};
export const Rule: Story = { ...story("rule"), name: "Rule entry" };
export const RulePhone: Story = {
  ...story("rule", true),
  name: "Rule entry on a phone",
};
export const Entry: Story = {
  ...story("entry"),
  name: "Changes waiting on an entry",
};
export const EntryPhone: Story = {
  ...story("entry", true),
  name: "Changes waiting on an entry on a phone",
};
export const Proposed: Story = { ...story("proposed"), name: "Proposed Rule" };
export const ProposedPhone: Story = {
  ...story("proposed", true),
  name: "Proposed Rule on a phone",
};
export const Broken: Story = { ...story("broken"), name: "Broken links" };
export const BrokenPhone: Story = {
  ...story("broken", true),
  name: "Broken links on a phone",
};
export const Overdue: Story = {
  ...story("overdue"),
  name: "Review date passed",
};
export const OverduePhone: Story = {
  ...story("overdue", true),
  name: "Review date passed on a phone",
};
export const ViewerEntry: Story = {
  ...story("viewer-entry"),
  name: "Viewer · a change is waiting",
};
export const ViewerEntryPhone: Story = {
  ...story("viewer-entry", true),
  name: "Viewer · a change is waiting on a phone",
};
export const Removed: Story = { ...story("removed"), name: "Removed entry" };
export const RemovedPhone: Story = {
  ...story("removed", true),
  name: "Removed entry on a phone",
};

const clipboard = trackClipboardRefusal();

function shortLinkRefusal(base: string): Story {
  return {
    ...story("reference"),
    beforeEach: clipboard.beforeEach,
    render: (args) => (
      <FrameWebBase.Provider value={base}>
        <KnowledgeStory {...args} />
      </FrameWebBase.Provider>
    ),
    play: async ({ canvas, canvasElement, userEvent }) => {
      const page = within(canvasElement.ownerDocument.body);
      await userEvent.click(
        canvas.getByRole("button", {
          name: "More for \u2068Annual billing\u2069",
        }),
      );
      await userEvent.click(
        await page.findByRole("menuitem", { name: "Copy link" }),
      );
      const manual = await page.findByLabelText("Text to copy");
      const expected = new URL(
        base + routePath("knowledge_link", { token: "9wx5hs3b" }),
        sampleBases.web,
      ).href;
      await expect(clipboard.writes).toEqual([expected]);
      await expect(manual.ownerDocument.getSelection()?.toString()).toBe(
        expected,
      );
    },
  };
}

export const EntryCopyRefused: Story = {
  ...shortLinkRefusal(""),
  name: "Published entry copy refused",
};

export const MountedEntryCopyRefused: Story = {
  ...shortLinkRefusal("/preview/team"),
  name: "Published entry copy refused at a nested mount",
};

function StockEntryAddress() {
  const [address, setAddress] = useState<string>();
  const session = useSpaceStorySession();
  return (
    <FrameWebBase.Provider value="">
      <SpaceStorySession.Provider value={session}>
        {address ? (
          <SpaceStoryDestination
            href={address}
            phone={false}
            session={session}
            navigate={setAddress}
            onBack={() => {
              setAddress(undefined);
            }}
          />
        ) : (
          <>
            <Button
              onClick={() => {
                const copied = clipboard.writes[0];
                const target = copied
                  ? sampleRouteAddress("", copied, {})
                  : undefined;
                if (target?.id === "knowledge_link") setAddress(target.href);
              }}
            >
              Open copied entry address
            </Button>
            <KnowledgeStory state="topic" />
          </>
        )}
      </SpaceStorySession.Provider>
    </FrameWebBase.Provider>
  );
}

export const StockEntryAliasAtRoot: Story = {
  name: "Copy and resolve an existing entry at the root mount",
  beforeEach: clipboard.beforeEach,
  render: () => <StockEntryAddress />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await canvas.findByRole("link", { name: /^Discounts/ }),
    );
    await userEvent.click(
      await canvas.findByRole("button", {
        name: "More for \u2068Discounts\u2069",
      }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Copy link" }),
    );
    const manual = await page.findByLabelText("Text to copy");
    const [href] = clipboard.writes;
    await expect(clipboard.writes).toHaveLength(1);
    await expect(href).toMatch(
      /^https:\/\/lorebay\.example\.com\/k\/[a-z\d]{8}$/,
    );
    await expect(manual.ownerDocument.getSelection()?.toString()).toBe(href);
    await userEvent.click(
      within(page.getByRole("dialog", { name: "Copy this text" })).getByRole(
        "button",
        { name: "Close" },
      ),
    );
    await userEvent.click(
      await canvas.findByRole("button", { name: "Open copied entry address" }),
    );
    await expect(
      await canvas.findByRole("heading", { name: "Discounts" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "Open copied entry address" }),
    ).not.toBeInTheDocument();
  },
};

const baseSample = knowledgeSample("reference");
const baseEntry = requiredFixture(
  entriesIn(baseSample.root).find((entry) => entry.id === "invoice-fields"),
  "Invoice fields entry",
);
const relayedAgent = requiredFixture(world.agents[0], "A sample agent");
const leadPerson = requiredFixture(world.people[0], "A sample person");

function replaceEntryInFolder(
  folder: Folder,
  targetId: string,
  replacement: LibraryEntry,
): Folder {
  return {
    ...folder,
    entries: folder.entries.map((item) =>
      item.id === targetId ? replacement : item,
    ),
    folders: folder.folders.map((child) =>
      replaceEntryInFolder(child, targetId, replacement),
    ),
  };
}

function findEntryPath(
  folder: Folder,
  targetId: string,
  prefix: readonly string[] = [],
): readonly string[] | undefined {
  if (folder.entries.some((item) => item.id === targetId)) return prefix;
  for (const child of folder.folders) {
    const found = findEntryPath(child, targetId, [...prefix, child.id]);
    if (found) return found;
  }
  return undefined;
}

function entryFlagStory(
  entryOverride: Partial<LibraryEntry>,
  opts: {
    phone?: boolean;
    role?: "owner" | "admin" | "contributor" | "viewer";
    provenanceOpen?: boolean;
    waiting?: {
      actor: string;
      age: string;
      group: "you" | "also";
      count: number;
    };
  } = {},
): Story {
  const entry: LibraryEntry = { ...baseEntry, ...entryOverride };
  const root = replaceEntryInFolder(baseSample.root, entry.id, entry);
  const path = findEntryPath(root, entry.id) ?? [];
  const phone = Boolean(opts.phone);
  const canWrite = opts.role !== "viewer";
  return {
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
    render: () => (
      <SampleAppFrame
        {...sharedFrame}
        area="spaces"
        section="knowledge"
        spaceId="crew"
        scrollPhoneWorkspace={phone}
        phonePage="full"
        singleKeyShortcuts={false}
        onSingleKeyShortcutsChange={() => undefined}
        onNavigate={() => undefined}
        onCreateSpace={() => undefined}
        onSignOut={() => undefined}
      >
        <KnowledgeView
          navigation={sampleNavigation(sharedFrame, undefined, canWrite)}
          namespace={world.org.slug}
          spaceId="crew"
          spaceSlug="crew"
          spaceName="Crew launch"
          root={root}
          location={{ path, entryId: entry.id }}
          query=""
          search={{ state: "ready", words: "", page: 1, hits: [] }}
          phone={phone}
          spacePageLayout
          canReview={canWrite}
          canEdit={canWrite}
          canFix={canWrite}
          activity={false}
          role={opts.role ?? "owner"}
          liveEntry
          provenanceOpen={opts.provenanceOpen}
          waiting={opts.waiting}
          changeLink={
            opts.waiting && canWrite
              ? { label: "Review", href: "#change", open: () => undefined }
              : undefined
          }
          versionCount={entry.version ?? 2}
          onMarkUpToDate={() => undefined}
          onReviewDate={() => undefined}
          onNotMeMark={() => undefined}
          onLocation={() => undefined}
          onQuery={() => undefined}
          onAction={() => undefined}
          onReview={() => undefined}
          onHealth={() => undefined}
          onFix={() => undefined}
        />
      </SampleAppFrame>
    ),
  };
}

export const EntryDueForLook: Story = {
  ...entryFlagStory({
    reviewBy: "2026-12-01",
    canMark: true,
    agentReads: { reads: 18, tasks: 3, days: 14 },
    flags: [
      { flag: "review_date_passed", label: "Review date passed · Dec 1" },
    ],
  }),
  name: "Entry due for a look",
};

export const EntryDueForLookPhone: Story = {
  ...entryFlagStory(
    {
      reviewBy: "2026-12-01",
      canMark: true,
      agentReads: { reads: 18, tasks: 3, days: 14 },
      flags: [
        { flag: "review_date_passed", label: "Review date passed · Dec 1" },
      ],
    },
    { phone: true },
  ),
  name: "Entry due for a look on a phone",
};

export const EntryTwoFlags: Story = {
  ...entryFlagStory({
    reviewBy: "2026-12-01",
    canMark: true,
    agentReads: { reads: 41, tasks: 6, days: 14 },
    flags: [
      { flag: "broken_link", count: 2, label: "2 broken links" },
      { flag: "review_date_passed", label: "Review date passed · Dec 1" },
    ],
  }),
  name: "Entry with two flags",
};

export const EntryTwoFlagsPhone: Story = {
  ...entryFlagStory(
    {
      reviewBy: "2026-12-01",
      canMark: true,
      agentReads: { reads: 41, tasks: 6, days: 14 },
      flags: [
        { flag: "broken_link", count: 2, label: "2 broken links" },
        { flag: "review_date_passed", label: "Review date passed · Dec 1" },
      ],
    },
    { phone: true },
  ),
  name: "Entry with two flags on a phone",
};

export const EntryOwnPartyContributor: Story = {
  ...entryFlagStory(
    {
      reviewBy: "2026-12-01",
      canMark: false,
      flags: [
        { flag: "review_date_passed", label: "Review date passed · Dec 1" },
      ],
    },
    { role: "contributor" },
  ),
  name: "Overdue review date · own-party Contributor",
};

export const EntryOwnPartyContributorPhone: Story = {
  ...entryFlagStory(
    {
      reviewBy: "2026-12-01",
      canMark: false,
      flags: [
        { flag: "review_date_passed", label: "Review date passed · Dec 1" },
      ],
    },
    { role: "contributor", phone: true },
  ),
  name: "Overdue review date · own-party Contributor on a phone",
};

export const EntryReviewDateDetails: Story = {
  ...entryFlagStory(
    {
      reviewBy: "2026-12-15",
      canMark: true,
      agentReads: { reads: 18, tasks: 3, days: 14 },
      markedUpToDateBy: {
        name: leadPerson.name,
        date: "Dec 1",
        note: `Relayed by ${relayedAgent.name}`,
      },
      markedUpToDate: {
        by: leadPerson.name,
        date: "Dec 1",
        relayedBy: { name: relayedAgent.name },
        notMe: {
          state: "available",
          operation: "not_me_knowledge",
          entry: { id: baseEntry.id, key: "K-24" },
          mark: "mark-token-1",
        },
      },
    },
    { role: "owner", provenanceOpen: true },
  ),
  name: "Review date in Details",
};

export const EntryReviewDateDetailsPhone: Story = {
  ...entryFlagStory(
    {
      reviewBy: "2026-12-15",
      canMark: true,
      agentReads: { reads: 18, tasks: 3, days: 14 },
      markedUpToDateBy: {
        name: leadPerson.name,
        date: "Dec 1",
        note: `Relayed by ${relayedAgent.name}`,
      },
      markedUpToDate: {
        by: leadPerson.name,
        date: "Dec 1",
        relayedBy: { name: relayedAgent.name },
        notMe: {
          state: "available",
          operation: "not_me_knowledge",
          entry: { id: baseEntry.id, key: "K-24" },
          mark: "mark-token-1",
        },
      },
    },
    { role: "owner", provenanceOpen: true, phone: true },
  ),
  name: "Review date in Details on a phone",
};

export const EntryRelayedMarkNotMe: Story = {
  ...entryFlagStory(
    {
      reviewBy: "2026-12-15",
      canMark: true,
      markedUpToDateBy: {
        name: leadPerson.name,
        date: "Dec 1",
        note: `Relayed by ${relayedAgent.name}`,
      },
      markedUpToDate: {
        by: leadPerson.name,
        date: "Dec 1",
        relayedBy: { name: relayedAgent.name },
        notMe: {
          state: "available",
          operation: "not_me_knowledge",
          entry: { id: baseEntry.id, key: "K-24" },
          mark: "mark-token-1",
        },
      },
    },
    { role: "owner", provenanceOpen: true },
  ),
  name: "Relayed mark · Not me",
};

export const EntryWaitingWithCount: Story = {
  ...entryFlagStory(
    {
      changeWaiting: true,
      canMark: true,
      flags: [{ flag: "change_waiting", count: 2, label: "2 changes waiting" }],
    },
    {
      role: "owner",
      waiting: {
        actor: relayedAgent.name,
        age: "2h",
        group: "you",
        count: 2,
      },
    },
  ),
  name: "Waiting change with count",
};

export const EntryViewerNoMark: Story = {
  ...entryFlagStory(
    {
      reviewBy: "2026-12-15",
      canMark: false,
      flags: [],
    },
    { role: "viewer" },
  ),
  name: "Viewer · may not mark",
};
