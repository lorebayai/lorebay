import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, waitFor, within } from "storybook/test";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import { SampleAppFrame } from "../../../../sample/frame-search";
import { requiredFixture } from "../../../../sample/required-fixture";
import { useSpaceStorySession } from "../../../../sample/space-story-route";
import {
  HealthStoryView,
  type HealthStoryScenario,
} from "../../../../sample/health-story";
import { world } from "@lorebay/ui/story-data";

function StoryFrame({
  scenario = "default",
  phone = false,
  phoneDetail = false,
}: {
  scenario?: HealthStoryScenario;
  phone?: boolean;
  phoneDetail?: boolean;
}) {
  const session = useSpaceStorySession();
  const space = requiredFixture(
    sharedFrame.spaces.find(({ id }) => id === "crew") ?? sharedFrame.spaces[0],
    "A sample space",
  );
  return (
    <SampleAppFrame
      {...sharedFrame}
      origin={{ session, phone }}
      area="spaces"
      section="knowledge"
      spaceId={space.id}
      breadcrumb={{
        ancestors: [
          { label: space.name, href: space.href },
          {
            label: "Knowledge",
            href: `/${world.org.slug}/${space.id}/knowledge`,
          },
        ],
        current: "Needs a look",
      }}
      onNavigate={() => undefined}
      onCreateSpace={() => undefined}
      onSignOut={() => undefined}
      singleKeyShortcuts={false}
      onSingleKeyShortcutsChange={() => undefined}
      scrollPhoneWorkspace={phone}
      phonePage="full"
    >
      <HealthStoryView
        scenario={scenario}
        phone={phone}
        phoneDetail={phoneDetail}
        navigation={sampleNavigation(sharedFrame, undefined, true)}
        namespace={world.org.slug}
        spaceId={space.id}
        spaceSlug={space.id}
        onBack={() => undefined}
        onOpenEntry={() => undefined}
      />
    </SampleAppFrame>
  );
}

const meta = {
  title: "Spaces/Knowledge/Health view",
  component: StoryFrame,
  parameters: { layout: "fullscreen" },
  args: { scenario: "default", phone: false, phoneDetail: false },
} satisfies Meta<typeof StoryFrame>;

export default meta;
type Story = StoryObj<typeof meta>;

function makeStory(
  scenario: HealthStoryScenario,
  name: string,
  options?: { phone?: boolean; phoneDetail?: boolean },
): Story {
  const phone = options?.phone ?? false;
  return {
    name,
    args: {
      scenario,
      phone,
      phoneDetail: options?.phoneDetail ?? false,
    },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const HealthView: Story = makeStory("default", "Health view");
export const HealthViewPhone: Story = makeStory(
  "default",
  "Health view on a phone",
  { phone: true },
);
export const HealthPhoneDetail: Story = makeStory(
  "default",
  "Health · phone detail",
  { phone: true, phoneDetail: true },
);
export const HealthEmpty: Story = makeStory("empty", "Health · no flags");
export const HealthEmptyPhone: Story = makeStory(
  "empty",
  "Health · no flags on a phone",
  { phone: true },
);
export const HealthAllUnused: Story = {
  ...makeStory("all-unused", "Health · all unused, none opened"),
  play: async ({ canvas }) => {
    await expect(
      canvas.getByText("Choose an entry to inspect it."),
    ).toBeVisible();
  },
};
export const HealthMultiFlag: Story = makeStory(
  "multi-flag",
  "Health · entry with two flags",
);
export const HealthBrokenLinks: Story = {
  ...makeStory("broken-links", "Health · broken links"),
  play: async ({ canvas }) => {
    const headline = canvas.getByRole("heading", {
      name: "2 links are broken",
    });
    await expect(headline).toBeVisible();
    const band = headline.closest("section");
    if (!band) throw new Error("Expected broken links problem band");
    await expect(within(band).getByText("Press list 2025")).toBeVisible();
    await expect(within(band).getByText("Studio photos")).toBeVisible();
  },
};
export const HealthMarkUpToDate: Story = {
  ...makeStory("default", "Health · mark up to date"),
  play: async ({ canvas, userEvent }) => {
    const dueGroup = canvas.getByRole("region", { name: "Check date passed" });
    await userEvent.click(
      within(dueGroup).getByRole("button", { name: /Phone support hours/i }),
    );
    await userEvent.click(canvas.getByRole("button", { name: "Still right" }));
    await waitFor(async () => {
      await expect(
        canvas.getByText("Marked 1 entry up to date."),
      ).toBeVisible();
    });
  },
};
export const HealthSameParty: Story = makeStory(
  "same-party",
  "Health · same-party refusal",
);
export const HealthSelectSeveral: Story = {
  ...makeStory("default", "Health · select several"),
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "List options" }));
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await body.findByRole("menuitem", { name: "Select several" }),
    );
    await userEvent.click(
      canvas.getByRole("checkbox", {
        name: "Select \u2068Phone support hours\u2069 to mark up to date",
      }),
    );
    await waitFor(async () => {
      await expect(
        canvas.getByRole("button", { name: "Mark up to date" }),
      ).toBeVisible();
    });
  },
};
export const HealthSelectSeveralPhone: Story = {
  ...makeStory("default", "Health · select several on a phone", {
    phone: true,
  }),
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "List options" }));
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await body.findByRole("menuitem", { name: "Select several" }),
    );
    await expect(
      canvas.getByRole("button", { name: "Select all" }),
    ).toBeVisible();
  },
};
export const HealthFolderFilter: Story = makeStory(
  "folder",
  "Health · folder filter",
);
export const HealthOffline: Story = makeStory("offline", "Health · offline");
export const HealthViewer: Story = {
  ...makeStory("viewer", "Health · viewer"),
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("region", { name: "Broken links" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("region", { name: "Not read in 90 days" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("region", { name: "Nothing links here" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: "Edit the links" }),
    ).not.toBeInTheDocument();
  },
};
export const HealthLongNames: Story = makeStory(
  "long-names",
  "Health · long names",
);
export const HealthLongNamesPhone: Story = makeStory(
  "long-names",
  "Health · long names on a phone",
  { phone: true },
);
