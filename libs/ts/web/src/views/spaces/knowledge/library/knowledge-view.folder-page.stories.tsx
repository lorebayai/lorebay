import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import { expect, within } from "storybook/test";
import { routePath } from "../../../../routes";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import { FrameWebBase } from "../../../../shell/app-frame";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { KnowledgeStory } from "../../../../sample/knowledge-story";
const meta = {
  title: "Spaces/Knowledge/Folder page",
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
export const FolderPage: Story = { ...story("topic"), name: "Folder page" };
export const FolderPagePhone: Story = {
  ...story("topic", true),
  name: "Folder page on a phone",
};
export const Deep: Story = { ...story("deep"), name: "Four levels down" };
export const DeepPhone: Story = {
  ...story("deep", true),
  name: "Four levels down on a phone",
};
export const EmptyFolder: Story = {
  ...story("empty-folder"),
  name: "Empty folder",
};
export const EmptyFolderPhone: Story = {
  ...story("empty-folder", true),
  name: "Empty folder on a phone",
};
export const UnreadFolder: Story = {
  ...story("unread-folder"),
  name: "Folder without reads",
};
export const UnreadFolderPhone: Story = {
  ...story("unread-folder", true),
  name: "Folder without reads on a phone",
};
export const ActivityHidden: Story = {
  ...story("activity-hidden"),
  name: "Folder with read activity disabled",
};
export const Paging: Story = { ...story("paging"), name: "Past 60 entries" };
export const PagingPhone: Story = {
  ...story("paging", true),
  name: "Past 60 entries on a phone",
};
export const PagingLongTitles: Story = {
  ...story("paging-long"),
  name: "Several pages of long titles",
};
export const PagingLongTitlesPhone: Story = {
  ...story("paging-long", true),
  name: "Several pages of long titles on a phone",
};
export const RootFolderTheRulesFilter: Story = {
  ...story("rules"),
  name: "Root folder, the Rules filter",
};
export const RootFolderTheRulesFilterPhone: Story = {
  ...story("rules", true),
  name: "Root folder, the Rules filter on a phone",
};
export const RulesLimit: Story = {
  args: {
    ...story("rules-limit").args,
    limitLineEnd: <SlotPlaceholder name="limitLineEnd" />,
  },
  name: "Rules near the limit",
};
export const RulesLimitPhone: Story = {
  ...story("rules-limit", true),
  name: "Rules near the limit on a phone",
};
export const RulesOverLimit: Story = {
  ...story("rules-over-limit"),
  name: "Rules over the limit",
};
export const RulesOverLimitPhone: Story = {
  ...story("rules-over-limit", true),
  name: "Rules over the limit on a phone",
};
export const General: Story = { ...story("general"), name: "General" };
export const GeneralPhone: Story = {
  ...story("general", true),
  name: "General on a phone",
};
export const Search: Story = {
  ...story("search"),
  name: "Search with results",
};
export const SearchPhone: Story = {
  ...story("search", true),
  name: "Search with results on a phone",
};
export const SearchEmpty: Story = {
  ...story("search-empty"),
  name: "Search with no matches",
};
export const SearchEmptyPhone: Story = {
  ...story("search-empty", true),
  name: "Search with no matches on a phone",
};
export const SearchFolder: Story = {
  ...story("search-folder"),
  name: "Search in a folder with results",
};
export const SearchFolderPhone: Story = {
  ...story("search-folder", true),
  name: "Search in a folder with results on a phone",
};
export const SearchFolderEmpty: Story = {
  ...story("search-folder-empty"),
  name: "Search in a folder with no matches",
};
export const SearchFolderEmptyPhone: Story = {
  ...story("search-folder-empty", true),
  name: "Search in a folder with no matches on a phone",
};
export const SearchCut: Story = {
  ...story("search-cut"),
  name: "Search with a long question",
};
export const SearchCutPhone: Story = {
  ...story("search-cut", true),
  name: "Search with a long question on a phone",
};

const clipboard = trackClipboardRefusal();
const mount = "/preview/team";
const knowledge = routePath("knowledge", {
  namespace: "rowanfield",
  space: "crew",
});

function canonicalCopy(state: string, suffix: string): Story {
  return {
    ...story(state, true),
    beforeEach: clipboard.beforeEach,
    render: (args) => (
      <FrameWebBase.Provider value={mount}>
        <KnowledgeStory {...args} />
      </FrameWebBase.Provider>
    ),
    play: async ({ canvas, canvasElement, userEvent }) => {
      const page = within(canvasElement.ownerDocument.body);
      await userEvent.click(
        canvas.getByRole("button", { name: "More for Knowledge" }),
      );
      await userEvent.click(
        await page.findByText("Copy link", { exact: true }),
      );
      const manual = await page.findByLabelText("Knowledge link");
      const expected = new URL(
        mount + knowledge + suffix,
        manual.ownerDocument.location.origin,
      ).href;
      await expect(clipboard.writes).toEqual([expected]);
      await expect(manual.ownerDocument.getSelection()?.toString()).toBe(
        expected,
      );
    },
  };
}

export const FolderCopyRefused: Story = {
  ...canonicalCopy("topic", "/pricing"),
  name: "Folder link copy refused",
};
export const RulesCopyRefused: Story = {
  ...canonicalCopy("rules", "?view=rules"),
  name: "Rules link copy refused",
};
