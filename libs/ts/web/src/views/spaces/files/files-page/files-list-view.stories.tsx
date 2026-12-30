import type { Meta, StoryObj } from "@storybook/react-vite";
import { FilesListStory } from "../../../../sample/files-list-story";

const meta = {
  title: "Spaces/Files/Files page",
  component: FilesListStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof FilesListStory>;

export default meta;
type Story = StoryObj<typeof meta>;

export const FilesList: Story = {
  args: { state: "grid", phone: false },
};

export const GridOpenSearch: Story = {
  args: { state: "grid-open-search", phone: false },
};

export const WithPins: Story = {
  args: { state: "with-pins", phone: false },
};

export const ActiveFilters: Story = {
  args: { state: "active-filters", phone: false },
};

export const ListView: Story = {
  args: { state: "list", phone: false },
};

export const SearchHits: Story = {
  args: { state: "search-hits", phone: false },
};

export const NothingFound: Story = {
  args: { state: "no-match", phone: false },
};

export const Failed: Story = {
  args: { state: "search-failed", phone: false },
};

export const EmptySeeTasks: Story = {
  args: { state: "empty-tasks", phone: false },
};

export const EmptyConnectAi: Story = {
  args: { state: "empty-connect", phone: false },
};

export const PhoneFilesList: Story = {
  args: { state: "grid", phone: true },
  globals: { viewport: { value: "mobile1" } },
};

export const PhoneSearchHits: Story = {
  args: { state: "search-hits", phone: true },
  globals: { viewport: { value: "mobile1" } },
};
