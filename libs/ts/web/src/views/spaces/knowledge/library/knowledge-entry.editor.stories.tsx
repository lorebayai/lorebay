import { useFormats } from "@lorebay/ui/format";
import { useTranslations } from "#translator";
import { world } from "@lorebay/ui/story-data";
import { Button } from "@lorebay/ui/button";
import { useState } from "react";
import { expect, fireEvent, waitFor, within } from "storybook/test";
import { arrangeFrame, sampleNavigation } from "../../../../sample/frame";
import {
  knowledgeDate,
  spaceKnowledgeRoot,
} from "../../../../sample/knowledge";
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
  type Draft,
  type KnowledgeDraftTarget,
} from "../editor/entry-draft";
import { EntryEditorPage } from "../editor/entry-workflow";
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
  return async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole("button", { name: choice }));
    await expect(
      canvas.getByRole("combobox", { name: "Folder" }),
    ).toHaveTextContent("Support");
    const publish = canvas.getByRole("button", { name: "Publish" });
    if (publishable) await expect(publish).toBeEnabled();
    else await expect(publish).toBeDisabled();
  };
}
export const ChangedMovedUseLatest: Story = {
  ...story("changed-moved"),
  name: "Changed since opened · use latest",
  play: resolveMove("Use latest version", false),
};
export const ChangedMovedKeepDraft: Story = {
  ...story("changed-moved"),
  name: "Changed since opened · keep my draft",
  play: resolveMove("Keep my draft", true),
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
      const confirm = await page.findByRole("region", {
        name: "Publish this change?",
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
      canvas.getByRole("textbox", { name: "Summary" }),
      "The current contacts for launch review.",
    );
    await userEvent.click(canvas.getByRole("radio", { name: "Write" }));
    await userEvent.type(
      canvas.getByRole("textbox", { name: "Body" }),
      "Ask the launch lead to confirm contact details.",
    );
    await userEvent.click(canvas.getByRole("combobox", { name: "Folder" }));
    await userEvent.click(await page.findByRole("option", { name: "Pricing" }));
    await publish();
    await copy(originalTitle, 1);

    await menu(originalTitle, "Edit entry");
    await userEvent.clear(title());
    await userEvent.type(title(), movedTitle);
    await userEvent.click(canvas.getByRole("combobox", { name: "Folder" }));
    await userEvent.click(await page.findByRole("option", { name: "Brand" }));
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

function KeptDraftJourney({ phone }: { phone: boolean }) {
  const root = spaceKnowledgeRoot("crew");
  const [first, second] = entriesIn(root);
  const space =
    world.spaces.find((item) => item.id === "crew") ?? world.spaces[0];
  if (!first || !second || !space) return null;
  return (
    <KeptDraftInner
      phone={phone}
      rootName={root.name}
      first={first}
      second={second}
      space={space}
    />
  );
}

function KeptDraftInner({
  phone,
  rootName,
  first,
  second,
  space,
}: {
  phone: boolean;
  rootName: string;
  first: NonNullable<ReturnType<typeof entriesIn>[number]>;
  second: NonNullable<ReturnType<typeof entriesIn>[number]>;
  space: (typeof world.spaces)[number];
}) {
  const t = useTranslations();
  const format = useFormats();
  const initial: KnowledgeDraftTarget = {
    mode: "entry",
    path: first.canonicalPath ?? [],
    entry: first,
    version: 1,
  };
  const [resolved, setResolved] = useState<KnowledgeDraftTarget>(initial);
  const [held] = useState<KnowledgeDraftTarget>(initial);
  const base = seedDraft(first, rootName);
  const [draft, setDraft] = useState<Draft>(base);
  const { replaced, shown, routeKey } = resolveKeptKnowledge(
    held,
    resolved,
    true,
  );
  const shownId = shown?.mode === "entry" ? shown.entry.id : "";
  return (
    <FrameWebBase.Provider value={mount}>
      <div role="toolbar" aria-label="Simulate entry changes">
        <Button
          onClick={() => {
            setResolved({
              mode: "entry",
              path: first.canonicalPath ?? [],
              entry: first,
              version: 2,
            });
          }}
        >
          Publish newer version
        </Button>
        <Button
          onClick={() => {
            setResolved({
              mode: "entry",
              path: first.canonicalPath ?? [],
              entry: second,
              version: 1,
            });
          }}
        >
          Replace path
        </Button>
        <output aria-label="Route key">{routeKey}</output>
        <output aria-label="Kept entry">{shownId}</output>
        <output aria-label="Replaced">{String(replaced)}</output>
      </div>
      <EntryEditorPage
        key={routeKey}
        namespace={world.org.slug}
        spaceId={space.id}
        spaceSlug={space.id}
        webBase={mount}
        navigation={sampleNavigation(arrangeFrame, undefined, true)}
        phone={phone}
        formId="kept-draft"
        spaceName={space.name}
        base={base}
        draft={draft}
        entries={[first, second]}
        folders={[rootName]}
        creating={false}
        canSetReviewDate={false}
        canMarkRule={false}
        impact={ruleImpact(t, format, 0, 0, "", "")}
        today={knowledgeDate}
        onUpdate={setDraft}
        folderOf={() => rootName}
        entryHref={() => undefined}
        onBack={() => {}}
        onDialog={() => {}}
      />
    </FrameWebBase.Provider>
  );
}

const playKeptDraft: Story["play"] = async ({ canvas, userEvent }) => {
  const initialKey = canvas.getByLabelText("Route key", {
    hidden: true,
  }).textContent;
  const initialEntry = canvas.getByLabelText("Kept entry", {
    hidden: true,
  }).textContent;
  await userEvent.click(canvas.getByRole("radio", { name: "Write" }));
  const body = canvas.getByRole("textbox", { name: "Body" });
  const typed = "Updated guidance kept across refreshes.";
  await userEvent.clear(body);
  await userEvent.type(body, typed);

  await fireEvent.click(
    canvas.getByRole("button", { name: "Publish newer version", hidden: true }),
  );
  await waitFor(async () => {
    await expect(
      canvas.getByLabelText("Route key", { hidden: true }),
    ).toHaveTextContent(initialKey);
  });
  await expect(canvas.getByRole("textbox", { name: "Body" })).toHaveValue(
    typed,
  );

  await fireEvent.click(
    canvas.getByRole("button", { name: "Replace path", hidden: true }),
  );
  await waitFor(async () => {
    await expect(
      canvas.getByLabelText("Replaced", { hidden: true }),
    ).toHaveTextContent("true");
  });
  await expect(
    canvas.getByLabelText("Kept entry", { hidden: true }),
  ).toHaveTextContent(initialEntry);
  await expect(
    canvas.getByLabelText("Route key", { hidden: true }),
  ).toHaveTextContent(initialKey);
  await expect(canvas.getByRole("textbox", { name: "Body" })).toHaveValue(
    typed,
  );
};

export const KeptDraftWhenChanged: Story = {
  name: "Kept draft when entry changes",
  render: () => <KeptDraftJourney phone={false} />,
  play: playKeptDraft,
};
export const KeptDraftWhenChangedPhone: Story = {
  name: "Kept draft when entry changes on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <KeptDraftJourney phone />,
  play: playKeptDraft,
};
