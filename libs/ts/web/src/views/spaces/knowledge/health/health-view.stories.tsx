import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import { HealthView as KnowledgeHealth } from "./health-view";
import { expect, waitFor, within } from "storybook/test";
import { knowledgeSample } from "../../../../sample/knowledge";
import { requiredFixture } from "../../../../sample/required-fixture";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { KnowledgeStory } from "../../../../sample/knowledge-story";
const meta = {
  title: "Spaces/Knowledge/Health view",
  component: KnowledgeStory,
  parameters: { layout: "fullscreen" },
  args: { state: "health" },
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
export const HealthView: Story = { ...story("health"), name: "Health view" };
export const HealthViewPhone: Story = {
  ...story("health", true),
  name: "Health view on a phone",
};
export const HealthEmpty: Story = {
  ...story("health-empty"),
  name: "Health · no flags",
};
export const HealthEmptyPhone: Story = {
  ...story("health-empty", true),
  name: "Health · no flags on a phone",
};

const emptyLibrary = knowledgeSample("health-empty").root;
const readableEntry = requiredFixture(
  emptyLibrary.entries.find((entry) => !entry.removed && !entry.proposed),
  "A readable Knowledge entry",
);

const reviewDueEntry = requiredFixture(
  emptyLibrary.entries.find(
    (entry) =>
      entry.id !== readableEntry.id && !entry.removed && !entry.proposed,
  ),
  "A second readable Knowledge entry",
);

export const ProjectedBrokenLink: Story = {
  ...story("health-empty"),
  name: "Projected broken link without link details",
  render: () => (
    <KnowledgeHealth
      root={{
        ...emptyLibrary,
        folders: [],
        entries: [
          {
            ...readableEntry,
            flag: "broken-links",
            reviewBy: undefined,
            linksTo: undefined,
          },
          {
            ...reviewDueEntry,
            flag: "review-due",
            reviewBy: undefined,
            linksTo: undefined,
          },
        ],
      }}
      navigation={sampleNavigation(sharedFrame, undefined, true)}
      namespace="rowanfield"
      spaceId="crew"
      spaceSlug="crew"
      phone={false}
      canFix
      waits={[]}
      changesByEntry={{}}
      onEntry={() => undefined}
      onBack={() => undefined}
      onMark={() => undefined}
    />
  ),
  play: async ({ canvas, canvasElement, userEvent }) => {
    const broken = canvas.getByText("Broken links", { selector: "dt" });
    await expect(broken.nextElementSibling).toHaveTextContent(/^1$/);
    await expect(
      canvas.queryByText("No entries need care."),
    ).not.toBeInTheDocument();
    const peer = new RegExp(reviewDueEntry.name);
    await expect(canvas.getByRole("button", { name: peer })).toBeVisible();
    await userEvent.click(canvas.getByRole("combobox", { name: "Flag" }));
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("option", { name: "Broken links" }),
    );
    await expect(
      canvas.getByRole("button", { name: new RegExp(readableEntry.name) }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: peer }),
    ).not.toBeInTheDocument();
  },
};

export const MarkReviewDate: Story = {
  ...story("health"),
  name: "Mark an entry up to date from Health",
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(canvas.getByRole("combobox", { name: "Flag" }));
    await userEvent.click(
      await page.findByRole("option", { name: "Review date passed" }),
    );
    const selected = canvas.getByRole("checkbox", {
      name: "Select \u2068Phone support hours\u2069 to mark up to date",
    });
    await userEvent.click(selected);
    await userEvent.click(
      canvas.getByRole("button", { name: "Mark up to date" }),
    );
    await waitFor(async () => {
      await expect(
        canvas.queryByRole("checkbox", {
          name: "Select \u2068Phone support hours\u2069 to mark up to date",
        }),
      ).not.toBeInTheDocument();
    });
  },
};
