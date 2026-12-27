import { expect, within } from "storybook/test";
import { routePath } from "../../../../routes";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import { sampleBases } from "../../../../sample/ways-in";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { PinnedSpaceFilesStory } from "../../../../sample/space-files-story";
const meta = {
  title: "Spaces/Files/All files",
  component: PinnedSpaceFilesStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof PinnedSpaceFilesStory>;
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
export const AllFiles: Story = {
  ...story("filtered"),
  name: "All files",
  args: { state: "filtered", selection: { query: "launch" } },
};
export const AllFilesPhone: Story = {
  ...story("all-files", true),
  name: "All files on a phone",
};
export const AllFilesDirect: Story = {
  ...story("all-files-direct"),
  name: "All files at its address",
};
export const AllFilesDirectPhone: Story = {
  ...story("all-files-direct", true),
  name: "All files at its address on a phone",
};
export const AllFilesPersonAdded: Story = {
  ...story("all-files-person-added"),
  name: "A person’s file in All files",
  args: {
    state: "all-files-person-added",
    selection: { query: "Partner briefing notes" },
  },
  tags: ["rtl"],
};
export const AllFilesPersonAddedPhone: Story = {
  ...story("all-files-person-added", true),
  name: "A person’s file in All files on a phone",
  args: {
    state: "all-files-person-added",
    phone: true,
    selection: { query: "Partner briefing notes" },
  },
};
export const Filtered: Story = { ...story("filtered"), name: "Filtered" };
export const FilteredPhone: Story = {
  ...story("filtered", true),
  name: "Filtered on a phone",
};
export const NoMatch: Story = {
  ...story("no-match"),
  name: "No matching files",
};
export const NoMatchPhone: Story = {
  ...story("no-match", true),
  name: "No matching files on a phone",
};
export const PhoneFilters: Story = {
  ...story("phone-filters"),
  name: "Phone filters",
};
export const PhoneFiltersPhone: Story = {
  ...story("phone-filters", true),
  name: "Phone filters on a phone",
};
export const Search: Story = { ...story("search"), name: "Search results" };
export const SearchPhone: Story = {
  ...story("search", true),
  name: "Search results on a phone",
};
export const PhoneAllFilesAndFilters: Story = {
  ...story("phone-filters", true),
  name: "Phone, All files and filters",
};

const clipboard = trackClipboardRefusal();

export const LibraryLinkCopyRefused: Story = {
  ...story("all-files-direct"),
  name: "Files library link copy refused",
  beforeEach: clipboard.beforeEach,
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Copy link" }));
    const page = within(canvasElement.ownerDocument.body);
    const manual = await page.findByLabelText("Text to copy");
    const expected = new URL(
      routePath("files", { namespace: "rowanfield", space: "crew" }),
      sampleBases.web,
    ).href;
    await expect(clipboard.writes).toEqual([expected]);
    await expect(manual.ownerDocument.getSelection()?.toString()).toBe(
      expected,
    );
  },
};

export const LibraryEvidence: Story = {
  ...story("default", true),
  name: "Open the evidence list from Files",
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", { name: "See all · Evidence for checks" }),
    );
    await expect(
      await page.findByRole("button", { name: "Sort: By goal" }),
    ).toBeVisible();
    await userEvent.click(page.getByRole("button", { name: "Filters · 1" }));
    await expect(
      await page.findByRole("button", {
        name: "Remove Evidence: \u2068Backs a check\u2069",
      }),
    ).toBeVisible();
  },
};
