import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, waitFor } from "storybook/test";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import {
  buildSampleHealth,
  sampleHealthItems,
} from "../../../../sample/knowledge-health";
import { KnowledgeStory } from "../../../../sample/knowledge-story";
import { HealthView as KnowledgeHealth } from "./health-view";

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
export const HealthFiltered: Story = {
  ...story("health-filtered"),
  name: "Health · review date passed",
  play: async ({ canvas, userEvent }) => {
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
export const HealthFilteredPhone: Story = {
  ...story("health-filtered", true),
  name: "Health · review date passed on a phone",
};
export const HealthViewer: Story = {
  ...story("health-viewer"),
  name: "Health · viewer",
  play: async ({ canvas }) => {
    await expect(
      canvas.queryByRole("button", { name: /^More/ }),
    ).not.toBeInTheDocument();
    await expect(canvas.getByText("Press contacts")).toBeVisible();
  },
};
export const HealthEmpty: Story = {
  ...story("health-empty"),
  name: "Health · no flags",
};
export const HealthEmptyPhone: Story = {
  ...story("health-empty", true),
  name: "Health · no flags on a phone",
};
export const HealthWaitsOnly: Story = {
  ...story("health-waits-only"),
  name: "Health · waits only",
  play: async ({ canvas }) => {
    await expect(
      canvas.getByText("No entries are flagged."),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: /Changes waiting/ }),
    ).toBeVisible();
  },
};

const filteredEmptySample = buildSampleHealth(
  "health",
  sampleHealthItems("health"),
  "unused",
  "pricing",
);

export const HealthFilteredEmpty: Story = {
  ...story("health"),
  name: "Health · filtered empty",
  render: () => (
    <KnowledgeHealth
      reader="person-owner"
      health={filteredEmptySample.health}
      waits={filteredEmptySample.waits}
      activeFlag="unused"
      activeFolder="pricing"
      navigation={sampleNavigation(sharedFrame, undefined, true)}
      namespace={world.org.slug}
      namespaceId="01950000-0000-7000-8000-000000000001"
      spaceId="01950000-0000-7000-8000-000000000002"
      spaceSlug="crew"
      phone={false}
      canWrite
      onEntry={() => undefined}
      onBack={() => undefined}
      onFlagChange={() => undefined}
      onFolderChange={() => undefined}
      onMark={() =>
        Promise.resolve({
          kind: "done",
          message: "",
          clearedIds: [],
          staleIds: [],
        })
      }
    />
  ),
  play: async ({ canvas }) => {
    await expect(
      canvas.getByText("No entries match this filter."),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Show all" }),
    ).toBeVisible();
  },
};
