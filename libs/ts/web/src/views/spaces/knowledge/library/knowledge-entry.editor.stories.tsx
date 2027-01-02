import { useFormats } from "@lorebay/ui/format";
import { IntlProvider, useMessages, useTranslations } from "#translator";
import { longUploadStem, world } from "@lorebay/ui/story-data";
import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { useState } from "react";
import { expect, waitFor, within } from "storybook/test";
import { UPLOAD_PART_BYTES } from "../../../../api/files";
import { arrangeFrame, sampleNavigation } from "../../../../sample/frame";
import { SampleAppFrame } from "../../../../sample/frame-search";
import {
  knowledgeDate,
  spaceKnowledgeRoot,
} from "../../../../sample/knowledge";
import { routePath } from "../../../../routes";
import { germanUploadMessages } from "../../../../sample/task-uploads";
import type { InlineUploadState } from "../../tasks/task-page/add-file";
import {
  admittedSampleDestination,
  sampleRouteAddress,
} from "../../../../sample/sample-destination";
import { SpaceStoryDestination } from "../../../../sample/space-story-route";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import {
  SpaceStorySession,
  useSpaceStorySession,
} from "../../../../sample/story-session";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  resolveKeptKnowledge,
  ruleImpact,
  seedDraft,
  slugifyKnowledgeSegment,
  type Draft,
  type KnowledgeDraftTarget,
} from "../editor/entry-draft";
import {
  EditorWaitingBand,
  EntryEditorActions,
  EntryEditorPage,
} from "../editor/entry-workflow";
import { KnowledgeView } from "./knowledge-view";
import { entriesIn } from "./model";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { KnowledgeEntryStory } from "../../../../sample/knowledge-entry-story";
const meta = {
  title: "Spaces/Knowledge/Editor",
  component: KnowledgeEntryStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof KnowledgeEntryStory>;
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
export const Editor: Story = { ...story("editor"), name: "Editor" };
export const EditorPhone: Story = {
  ...story("editor", true),
  name: "Editor on a phone",
};
export const EditorDirty: Story = {
  ...story("editor-dirty"),
  name: "Editor · unsaved changes",
};
export const EditorDirtyPhone: Story = {
  ...story("editor-dirty", true),
  name: "Editor · unsaved changes on a phone",
};
export const RuleTicked: Story = {
  ...story("rule-ticked"),
  name: "Rule ticked",
};
export const RuleTickedPhone: Story = {
  ...story("rule-ticked", true),
  name: "Rule ticked on a phone",
};
export const RulesLimit: Story = {
  ...story("rules-limit"),
  name: "Rules limit",
};
export const RulesLimitPhone: Story = {
  ...story("rules-limit", true),
  name: "Rules limit on a phone",
};
export const SecretRemoved: Story = {
  ...story("secret-removed"),
  name: "Secret removed",
};
export const SecretRemovedPhone: Story = {
  ...story("secret-removed", true),
  name: "Secret removed on a phone",
};
export const ChangedSinceOpened: Story = {
  ...story("changed-since-opened"),
  name: "Changed Since Opened",
};
export const ChangedSinceOpenedPhone: Story = {
  ...story("changed-since-opened", true),
  name: "Changed since opened on a phone",
};
export const ChangedMoved: Story = {
  ...story("changed-moved"),
  name: "Changed since opened · moved",
};
export const ChangedMovedPhone: Story = {
  ...story("changed-moved", true),
  name: "Changed since opened · moved on a phone",
};
export const ChangedTitleSummary: Story = {
  ...story("changed-title-summary"),
  name: "Changed since opened · title and summary",
};
export const ChangedTitleSummaryPhone: Story = {
  ...story("changed-title-summary", true),
  name: "Changed since opened · title and summary on a phone",
};
export const ChangedKind: Story = {
  ...story("changed-kind"),
  name: "Changed since opened · now a Rule",
};
export const ChangedKindPhone: Story = {
  ...story("changed-kind", true),
  name: "Changed since opened · now a Rule on a phone",
};
export const ChangedBodySummary: Story = {
  ...story("changed-body-summary"),
  name: "Changed since opened · body and summary",
};
export const ChangedBodySummaryPhone: Story = {
  ...story("changed-body-summary", true),
  name: "Changed since opened · body and summary on a phone",
};
export const ChangedLong: Story = {
  ...story("changed-long"),
  name: "Changed since opened · long body",
};
export const ChangedLongPhone: Story = {
  ...story("changed-long", true),
  name: "Changed since opened · long body on a phone",
};
function resolveMove(choice: string, publishable: boolean): Story["play"] {
  return async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("dialog");
    await userEvent.click(
      await within(dialog).findByRole("button", { name: choice }),
    );
    await userEvent.click(
      canvas.getByRole("button", { name: "Editor options" }),
    );
    await expect(
      await page.findByRole("combobox", { name: "Folder" }),
    ).toHaveTextContent("Support");
    await userEvent.keyboard("{Escape}");
    const publish = canvas.getByRole("button", { name: "Publish" });
    if (publishable) await expect(publish).toBeEnabled();
    else await expect(publish).toHaveAttribute("aria-disabled", "true");
  };
}
export const ChangedMovedUseLatest: Story = {
  ...story("changed-moved"),
  name: "Changed since opened · use latest",
  play: resolveMove("See Dana’s text", false),
};
export const ChangedMovedKeepDraft: Story = {
  ...story("changed-moved"),
  name: "Changed since opened · keep my draft",
  play: resolveMove("Use mine", true),
};
export const Publish: Story = {
  ...story("publish"),
  name: "Publish confirmation",
};
export const PublishPhone: Story = {
  ...story("publish", true),
  name: "Publish confirmation on a phone",
};
export const Propose: Story = {
  ...story("propose"),
  name: "Contributor editor",
};
export const ProposePhone: Story = {
  ...story("propose", true),
  name: "Contributor editor on a phone",
};
export const Proposal: Story = {
  ...story("proposal"),
  name: "Ask for approval preview",
};
export const ProposalPhone: Story = {
  ...story("proposal", true),
  name: "Proposal Phone",
};
export const NewEntry: Story = { ...story("new-entry"), name: "New entry" };
export const NewEntryPhone: Story = {
  ...story("new-entry", true),
  name: "New entry on a phone",
};

const clipboard = trackClipboardRefusal();
const mount = "/preview/team";
const originalTitle = "Launch contacts";
const movedTitle = "Launch contacts and approvals";

function PublishedAddressJourney() {
  const session = useSpaceStorySession();
  const [address, setAddress] = useState<string>();
  return (
    <FrameWebBase.Provider value={mount}>
      <SpaceStorySession.Provider value={session}>
        <Button
          onClick={() => {
            const copied = clipboard.writes[0];
            const target = copied
              ? sampleRouteAddress(mount, copied, {})
              : undefined;
            if (target?.id === "knowledge_link") setAddress(target.href);
          }}
        >
          Open copied entry address
        </Button>
        {address && (
          <Button
            onClick={() => {
              setAddress(undefined);
            }}
          >
            Return to the editor
          </Button>
        )}
        <div hidden={!!address}>
          <KnowledgeEntryStory state="new-entry" />
        </div>
        {address && (
          <section aria-label="Copied address">
            {admittedSampleDestination(address, {}, { session }) && (
              <output aria-label="Resolved entry address">
                {admittedSampleDestination(address, {}, { session })?.canonical}
              </output>
            )}
            <SpaceStoryDestination
              href={address}
              session={session}
              phone={false}
              navigate={setAddress}
              onBack={() => {
                setAddress(undefined);
              }}
            />
          </section>
        )}
      </SpaceStorySession.Provider>
    </FrameWebBase.Provider>
  );
}

export const EntryAliasAfterEditing: Story = {
  name: "Published entry copy refused after moving and renaming",
  render: () => <PublishedAddressJourney />,
  beforeEach: clipboard.beforeEach,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const title = () => canvas.getByRole("textbox", { name: "Title" });
    async function menu(name: string, action: string) {
      await userEvent.click(
        await canvas.findByRole("button", {
          name: `More for \u2068${name}\u2069`,
        }),
      );
      await userEvent.click(
        await page.findByRole("menuitem", { name: action }),
      );
    }
    async function publish() {
      await userEvent.click(canvas.getByRole("button", { name: "Publish" }));
      const confirm = await page.findByRole("dialog", {
        name: "Publish?",
      });
      await userEvent.click(
        within(confirm).getByRole("button", { name: "Publish" }),
      );
    }
    async function copy(name: string, count: number) {
      await menu(name, "Copy link");
      const manual = await page.findByLabelText("Text to copy");
      const copied = clipboard.writes.at(-1);
      await expect(clipboard.writes).toHaveLength(count);
      await expect(copied).toMatch(
        /^https:\/\/lorebay\.example\.com\/preview\/team\/k\/[a-z\d]{8}$/,
      );
      await expect(manual.ownerDocument.getSelection()?.toString()).toBe(
        copied,
      );
      const copyDialog = page.getByRole("dialog", { name: "Copy this text" });
      await userEvent.click(
        within(copyDialog).getByRole("button", { name: "Close" }),
      );
      await waitFor(async () => {
        await expect(manual).not.toBeVisible();
      });
    }

    await userEvent.clear(title());
    await userEvent.type(title(), originalTitle);
    await userEvent.type(
      canvas.getByRole("textbox", { name: "In one sentence" }),
      "The current contacts for launch review.",
    );
    await userEvent.type(
      canvas.getByRole("textbox", { name: "Body" }),
      "Ask the launch lead to confirm contact details.",
    );
    await userEvent.click(canvas.getByRole("combobox", { name: "Folder" }));
    await userEvent.click(await page.findByRole("option", { name: "Pricing" }));
    await publish();
    await copy(originalTitle, 1);

    await userEvent.click(canvas.getByRole("button", { name: /^Edit$/u }));
    await userEvent.clear(title());
    await userEvent.type(title(), movedTitle);
    await userEvent.click(
      canvas.getByRole("button", { name: "Editor options" }),
    );
    await userEvent.click(
      await page.findByRole("combobox", { name: "Folder" }),
    );
    await userEvent.click(await page.findByRole("option", { name: "Brand" }));
    await userEvent.keyboard("{Escape}");
    await publish();
    await copy(movedTitle, 2);
    await expect(clipboard.writes[1]).toBe(clipboard.writes[0]);
    await userEvent.click(
      canvas.getByRole("button", { name: "Open copied entry address" }),
    );
    const copiedPage = within(
      await canvas.findByRole("region", { name: "Copied address" }),
    );
    await expect(
      await copiedPage.findByText(
        "Ask the launch lead to confirm contact details.",
      ),
    ).toBeVisible();
    await expect(
      await copiedPage.findByRole("heading", { name: movedTitle }),
    ).toBeVisible();
    await expect(
      copiedPage.getByLabelText("Resolved entry address"),
    ).toHaveTextContent(/\/brand\/launch-contacts$/);
    await userEvent.click(
      canvas.getByRole("button", { name: "Return to the editor" }),
    );

    await menu(movedTitle, "Remove entry");
    const removal = await page.findByRole("alertdialog", {
      name: "Remove this entry?",
    });
    await userEvent.click(
      within(removal).getByRole("button", { name: "Remove" }),
    );
    await expect(await canvas.findByText("Entry removed")).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "Open copied entry address" }),
    );
    const removedPage = within(
      await canvas.findByRole("region", { name: "Copied address" }),
    );
    await expect(
      removedPage.queryByLabelText("Resolved entry address"),
    ).not.toBeInTheDocument();
    await expect(
      removedPage.queryByRole("heading", { name: movedTitle }),
    ).not.toBeInTheDocument();
    await userEvent.click(
      canvas.getByRole("button", { name: "Return to the editor" }),
    );
    await expect(canvas.getByText("Entry removed")).toBeVisible();
  },
};

function keptFixture() {
  const root = spaceKnowledgeRoot("crew");
  const [first, second] = entriesIn(root);
  const space =
    world.spaces.find((item) => item.id === "crew") ?? world.spaces[0];
  if (!first || !second || !space)
    throw new Error("Missing sample Knowledge entry.");
  return { root, first, second, space };
}
const {
  root: keptRoot,
  first: keptFirst,
  second: keptSecond,
  space: keptSpace,
} = keptFixture();

function KeptDraftStory({ phone }: { phone: boolean }) {
  const t = useTranslations();
  const format = useFormats();
  const initial: KnowledgeDraftTarget = {
    mode: "entry",
    path: keptFirst.canonicalPath ?? [],
    entry: keptFirst,
    version: 1,
  };
  const replacement: KnowledgeDraftTarget = {
    mode: "entry",
    path: keptFirst.canonicalPath ?? [],
    entry: keptSecond,
    version: 1,
  };
  const { routeKey } = resolveKeptKnowledge(initial, replacement, true);
  const base = seedDraft(keptFirst, keptRoot.name);
  const [draft, setDraft] = useState<Draft>(() => ({
    ...base,
    body: "Updated guidance kept when the entry moved and its path was replaced.",
  }));
  return (
    <FrameWebBase.Provider value={mount}>
      <EntryEditorPage
        key={routeKey}
        namespace={world.org.slug}
        spaceId={keptSpace.id}
        spaceSlug={keptSpace.id}
        webBase={mount}
        navigation={sampleNavigation(arrangeFrame, undefined, true)}
        phone={phone}
        formId="kept-draft"
        spaceName={keptSpace.name}
        base={base}
        draft={draft}
        entries={[keptFirst, keptSecond]}
        folders={[keptRoot.name]}
        creating={false}
        canSetReviewDate={false}
        canMarkRule={false}
        impact={ruleImpact(t, format, 0, 0, "", "")}
        today={knowledgeDate}
        onUpdate={setDraft}
        folderOf={() => keptRoot.name}
        entryHref={() => undefined}
        onBack={() => {}}
        onDialog={() => {}}
      />
    </FrameWebBase.Provider>
  );
}

export const KeptDraftWhenChanged: Story = {
  name: "Kept draft when entry changes",
  render: () => <KeptDraftStory phone={false} />,
};
export const KeptDraftWhenChangedPhone: Story = {
  name: "Kept draft when entry changes on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <KeptDraftStory phone />,
};

function BlockedEditorStory({
  phone,
  kind,
}: {
  phone: boolean;
  kind: "archived" | "held" | "write-lost";
}) {
  const t = useTranslations();
  const format = useFormats();
  const base = seedDraft(keptFirst, keptRoot.name);
  const [draft, setDraft] = useState<Draft>(() => ({
    ...base,
    body: "Updated refund guidance kept while writing is paused.",
  }));
  const reason =
    kind === "archived"
      ? t("web.library.client.archivedSpaceReason", {
          space: `\u2068${keptSpace.name}\u2069`,
        })
      : kind === "held"
        ? "This space is temporarily held for review."
        : t("web.library.client.writeLost");
  const baseNav = sampleNavigation(arrangeFrame, undefined, true);
  const navigation =
    kind === "write-lost"
      ? { ...baseNav, permissions: new Set(["read_content"] as const) }
      : baseNav;
  return (
    <FrameWebBase.Provider value={mount}>
      <EntryEditorPage
        namespace={world.org.slug}
        spaceId={keptSpace.id}
        spaceSlug={keptSpace.id}
        webBase={mount}
        navigation={navigation}
        phone={phone}
        formId={`blocked-editor-${kind}`}
        spaceName={keptSpace.name}
        base={base}
        draft={draft}
        entries={[keptFirst]}
        folders={[keptRoot.name]}
        creating={false}
        canSetReviewDate={false}
        canMarkRule={false}
        impact={ruleImpact(t, format, 0, 0, "", "")}
        blocked={reason}
        today={knowledgeDate}
        onUpdate={setDraft}
        folderOf={() => keptRoot.name}
        entryHref={() => undefined}
        actions={
          <EntryEditorActions
            phone={phone}
            formId={`blocked-editor-${kind}`}
            spaceName={keptSpace.name}
            base={base}
            draft={draft}
            contributor={false}
            restriction={reason}
            onClose={() => {}}
          />
        }
        onBack={() => {}}
        onDialog={() => {}}
      />
    </FrameWebBase.Provider>
  );
}

export const ArchivedWhileEditing: Story = {
  name: "Archived while editing",
  render: () => <BlockedEditorStory phone={false} kind="archived" />,
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("button", { name: "Publish" }),
    ).toHaveAttribute("aria-disabled", "true");
    await expect(
      canvas.getByText(/is archived, so this can’t be published\./u),
    ).toBeVisible();
  },
};
export const ArchivedWhileEditingPhone: Story = {
  name: "Archived while editing on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <BlockedEditorStory phone kind="archived" />,
};
export const HeldWhileEditing: Story = {
  name: "Held while editing",
  render: () => <BlockedEditorStory phone={false} kind="held" />,
};
export const WriteLostWhileEditing: Story = {
  name: "Write lost while editing",
  render: () => <BlockedEditorStory phone={false} kind="write-lost" />,
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("button", { name: "Publish" }),
    ).toHaveAttribute("aria-disabled", "true");
    await expect(
      canvas.getByText(
        "You can only read this space now, so this can’t be published.",
      ),
    ).toBeVisible();
  },
};

export const NonLatinCombiningMarks: Story = {
  name: "Non-Latin combining marks",
  ...story("new-entry"),
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await expect(slugifyKnowledgeSegment("हिन्दी नियम")).toBe("हिन्दी-नियम");
    await expect(slugifyKnowledgeSegment("ภาษาไทย คู่มือ")).toBe("ภาษาไทย-คู่มือ");
    await expect(slugifyKnowledgeSegment("Re\u0301sume\u0301")).toBe("résumé");

    await userEvent.clear(canvas.getByRole("textbox", { name: "Title" }));
    await userEvent.type(
      canvas.getByRole("textbox", { name: "Title" }),
      "हिन्दी नियम",
    );
    await userEvent.type(
      canvas.getByRole("textbox", { name: "In one sentence" }),
      "Short summary for the Hindi policy entry.",
    );
    await userEvent.type(
      canvas.getByRole("textbox", { name: "Body" }),
      "Guidance kept under its full Devanagari path segment.",
    );
    await userEvent.click(canvas.getByRole("combobox", { name: "Folder" }));
    await userEvent.click(await page.findByRole("option", { name: "Pricing" }));
    await userEvent.click(canvas.getByRole("button", { name: "Publish" }));
    const confirm = await page.findByRole("dialog", {
      name: "Publish?",
    });
    await userEvent.click(
      within(confirm).getByRole("button", { name: "Publish" }),
    );
    await expect(
      await canvas.findByRole("heading", { name: "हिन्दी नियम" }),
    ).toBeVisible();
    const entryLink = canvas.getByRole("link", { name: "हिन्दी नियम" });
    await expect(entryLink).toBeVisible();
    await expect(
      decodeURIComponent(entryLink.getAttribute("href") ?? ""),
    ).toMatch(/\/pricing\/हिन्दी-नियम$/u);
  },
};

function InlineEditorVariantStory({
  phone,
  ruleUnchanged = false,
  unsupported = false,
  waiting = false,
}: {
  phone: boolean;
  ruleUnchanged?: boolean;
  unsupported?: boolean;
  waiting?: boolean;
}) {
  const t = useTranslations();
  const format = useFormats();
  const agent = world.agents[0];
  const base: Draft = {
    ...seedDraft(keptFirst, keptRoot.name),
    rule: ruleUnchanged ? true : keptFirst.rule,
    body: unsupported
      ? "## Refund bands\n\n| Reason | Share back |\n| --- | --- |\n| Small flaw | 20% |"
      : keptFirst.body,
  };
  const [draft, setDraft] = useState<Draft>(base);
  const navigation = sampleNavigation(arrangeFrame, undefined, true);
  const spaceHref = routePath("space", {
    namespace: world.org.slug,
    space: keptSpace.id,
  });
  const entryEditor = (
    <EntryEditorPage
      namespace={world.org.slug}
      spaceId={keptSpace.id}
      spaceSlug={keptSpace.id}
      webBase={mount}
      navigation={navigation}
      phone={phone}
      formId="variant-editor"
      spaceName={keptSpace.name}
      base={base}
      draft={draft}
      entries={[keptFirst, keptSecond]}
      folders={[keptRoot.name]}
      creating={false}
      canSetReviewDate={false}
      canMarkRule={ruleUnchanged}
      impact={ruleImpact(
        t,
        format,
        ruleUnchanged ? 7200 : 0,
        ruleUnchanged ? 10_000 : 0,
        base.body,
        draft.body,
      )}
      today={knowledgeDate}
      onUpdate={setDraft}
      folderOf={() => keptRoot.name}
      entryHref={() => undefined}
      waitingBand={
        waiting && agent ? (
          <EditorWaitingBand
            hue="rules"
            phone={phone}
            actor={{
              name: agent.name,
              bareName: agent.name,
              harness: agent.harness,
            }}
            label={t("web.library.client.review")}
            onReview={() => {}}
          />
        ) : undefined
      }
      actions={
        <EntryEditorActions
          phone={phone}
          formId="variant-editor"
          spaceName={keptSpace.name}
          base={base}
          draft={draft}
          contributor={false}
          onClose={() => {}}
        />
      }
      onBack={() => {}}
      onDialog={() => {}}
    />
  );
  if (phone) {
    return (
      <FrameWebBase.Provider value={mount}>{entryEditor}</FrameWebBase.Provider>
    );
  }
  return (
    <FrameWebBase.Provider value={mount}>
      <SampleAppFrame
        {...arrangeFrame}
        area="spaces"
        section="knowledge"
        spaceId={keptSpace.id}
        breadcrumb={{
          ancestors: [{ label: keptSpace.name, href: spaceHref }],
          current: "Knowledge",
        }}
        spacePageLayout
        scrollPhoneWorkspace
        phonePage="full"
        singleKeyShortcuts={false}
        onSingleKeyShortcutsChange={() => {}}
        onNavigate={() => {}}
        onCreateSpace={() => {}}
        onSignOut={() => {}}
      >
        <KnowledgeView
          namespace={world.org.slug}
          spaceId={keptSpace.id}
          spaceSlug={keptSpace.id}
          webBase={mount}
          navigation={navigation}
          root={keptRoot}
          location={{
            path: keptFirst.canonicalPath ?? [],
            entryId: keptFirst.id,
          }}
          query=""
          phone={false}
          canReview={false}
          canEdit
          canFix
          spacePageLayout
          spaceName={keptSpace.name}
          entryEditor={entryEditor}
          onLocation={() => {}}
          onQuery={() => {}}
          onAction={() => {}}
          onReview={() => {}}
          onFix={() => {}}
        />
      </SampleAppFrame>
    </FrameWebBase.Provider>
  );
}

export const RuleUnchangedPhone: Story = {
  name: "Rule unchanged on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <InlineEditorVariantStory phone ruleUnchanged />,
};

export const UnsupportedMarkdownEditor: Story = {
  name: "Editor · unsupported Markdown",
  render: () => <InlineEditorVariantStory phone={false} unsupported />,
};

export const WaitingChange: Story = {
  name: "Editor · waiting change",
  render: () => <InlineEditorVariantStory phone={false} waiting />,
};

export const WaitingChangePhone: Story = {
  name: "Editor · waiting change on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <InlineEditorVariantStory phone waiting />,
};

function EditorAttachmentUploadStory({
  phone,
  upload,
  fileName,
  fileSize,
  movedPartial = false,
}: {
  phone: boolean;
  upload: InlineUploadState;
  fileName: string;
  fileSize: number;
  movedPartial?: boolean;
}) {
  const t = useTranslations();
  const format = useFormats();
  const base = seedDraft(keptFirst, keptRoot.name);
  const sampleFile = Object.defineProperty(
    new File(["sample"], fileName),
    "size",
    {
      value: fileSize,
    },
  );
  const [draft, setDraft] = useState<Draft>(() => ({
    ...base,
    body: "Updated launch guidance that stays in the editor if the file cannot be sent.",
    attachments: [
      {
        id: "saved-1",
        name: "launch-rules-summary.pdf",
        href: "#launch-rules-summary",
        by: world.me.name,
        date: "Nov 25",
      },
      {
        id: "saved-2",
        name: "launch-checklist-final.xlsx",
        href: "#launch-checklist-final",
        by: world.people[1]?.name ?? world.me.name,
        date: "Nov 24",
      },
    ],
    attachmentFile: sampleFile,
  }));
  const [currentUpload, setCurrentUpload] = useState<
    InlineUploadState | undefined
  >(upload);
  const navigation = sampleNavigation(arrangeFrame, undefined, true);
  const spaceHref = routePath("space", {
    namespace: world.org.slug,
    space: keptSpace.id,
  });
  const banner = movedPartial ? (
    <Notice tone="warning" role="status">
      Lorebay moved the entry, then couldn’t save your other changes.
    </Notice>
  ) : undefined;
  const entryEditor = (
    <EntryEditorPage
      namespace={world.org.slug}
      spaceId={keptSpace.id}
      spaceSlug={keptSpace.id}
      webBase={mount}
      navigation={navigation}
      phone={phone}
      formId="attachment-upload"
      spaceName={keptSpace.name}
      base={base}
      draft={draft}
      entries={[keptFirst, keptSecond]}
      folders={[keptRoot.name]}
      creating={false}
      canSetReviewDate={false}
      canMarkRule={false}
      canAttach
      impact={ruleImpact(t, format, 0, 0, "", "")}
      today={knowledgeDate}
      spaceBanner={phone ? banner : undefined}
      attachmentUpload={currentUpload}
      onAttachmentChange={() => {
        setCurrentUpload(undefined);
      }}
      onRetryAttachment={() => {
        setCurrentUpload((prev) =>
          prev ? { ...prev, phase: "sending" } : undefined,
        );
      }}
      onUpdate={setDraft}
      folderOf={() => keptRoot.name}
      entryHref={() => undefined}
      actions={
        <EntryEditorActions
          phone={phone}
          formId="attachment-upload"
          spaceName={keptSpace.name}
          base={base}
          draft={draft}
          contributor={false}
          busy={currentUpload?.phase === "sending"}
          onClose={() => {}}
        />
      }
      onBack={() => {}}
      onDialog={() => {}}
    />
  );
  return (
    <FrameWebBase.Provider value={mount}>
      <SampleAppFrame
        {...arrangeFrame}
        area="spaces"
        section="knowledge"
        spaceId={keptSpace.id}
        breadcrumb={{
          ancestors: [{ label: keptSpace.name, href: spaceHref }],
          current: "Knowledge",
        }}
        spacePageLayout
        scrollPhoneWorkspace
        phonePage="full"
        singleKeyShortcuts={false}
        onSingleKeyShortcutsChange={() => {}}
        onNavigate={() => {}}
        onCreateSpace={() => {}}
        onSignOut={() => {}}
      >
        <KnowledgeView
          namespace={world.org.slug}
          spaceId={keptSpace.id}
          spaceSlug={keptSpace.id}
          webBase={mount}
          navigation={navigation}
          root={keptRoot}
          location={{
            path: keptFirst.canonicalPath ?? [],
            entryId: keptFirst.id,
          }}
          query=""
          phone={phone}
          canReview={false}
          canEdit
          canFix
          spacePageLayout
          spaceName={keptSpace.name}
          spaceBanner={!phone ? banner : undefined}
          entryEditor={entryEditor}
          onLocation={() => {}}
          onQuery={() => {}}
          onAction={() => {}}
          onReview={() => {}}
          onFix={() => {}}
        />
      </SampleAppFrame>
    </FrameWebBase.Provider>
  );
}

export const EditorAttachmentChosen: Story = {
  name: "Attachment chosen",
  render: () => (
    <EditorAttachmentUploadStory
      phone={false}
      fileName="signed-catering-quote.pdf"
      fileSize={2_400_000}
      upload={{ phase: "chosen", received: 0 }}
    />
  ),
};

export const EditorAttachmentSending: Story = {
  name: "Attachment sending",
  render: () => (
    <EditorAttachmentUploadStory
      phone={false}
      fileName="signed-catering-quote.pdf"
      fileSize={UPLOAD_PART_BYTES * 3}
      upload={{ phase: "sending", received: UPLOAD_PART_BYTES * 2 }}
    />
  ),
};

export const EditorAttachmentNetwork: Story = {
  name: "Attachment connection failure",
  render: () => (
    <EditorAttachmentUploadStory
      phone={false}
      fileName="signed-catering-quote.pdf"
      fileSize={UPLOAD_PART_BYTES * 3}
      upload={{
        phase: "failed",
        received: UPLOAD_PART_BYTES,
        code: "network",
      }}
    />
  ),
};

export const EditorAttachmentNetworkPhone: Story = {
  name: "Attachment connection failure on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <EditorAttachmentUploadStory
      phone
      fileName="signed-catering-quote.pdf"
      fileSize={UPLOAD_PART_BYTES * 3}
      upload={{
        phase: "failed",
        received: UPLOAD_PART_BYTES,
        code: "network",
      }}
    />
  ),
};

export const EditorAttachmentTooBig: Story = {
  name: "Attachment too big",
  render: () => (
    <EditorAttachmentUploadStory
      phone={false}
      fileName="launch-film.mov"
      fileSize={120_000_000}
      upload={{ phase: "refused", received: 0, status: 413 }}
    />
  ),
};

export const EditorAttachmentMovedPartial: Story = {
  name: "Attachment moved partial",
  render: () => (
    <EditorAttachmentUploadStory
      phone={false}
      movedPartial
      fileName="signed-catering-quote.pdf"
      fileSize={UPLOAD_PART_BYTES * 3}
      upload={{
        phase: "failed",
        received: UPLOAD_PART_BYTES,
        code: "network",
      }}
    />
  ),
};

export const EditorAttachmentLongPhone: Story = {
  name: "Attachment long name on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  decorators: [
    function GermanUploadText(StoryView) {
      const messages = useMessages() as {
        web: { taskFiles: Record<string, string> };
      };
      return (
        <IntlProvider
          locale="de"
          messages={{
            ...messages,
            web: {
              ...messages.web,
              taskFiles: { ...messages.web.taskFiles, ...germanUploadMessages },
            },
          }}
        >
          <StoryView />
        </IntlProvider>
      );
    },
  ],
  render: () => (
    <EditorAttachmentUploadStory
      phone
      fileName={`${longUploadStem}.pdf`}
      fileSize={UPLOAD_PART_BYTES * 3}
      upload={{
        phase: "failed",
        received: UPLOAD_PART_BYTES,
        code: "network",
      }}
    />
  ),
};
