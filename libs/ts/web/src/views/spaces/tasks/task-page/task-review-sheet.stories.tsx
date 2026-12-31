import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  createRef,
  useContext,
  useImperativeHandle,
  useState,
  type Ref,
} from "react";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { routePath, type RouteId } from "../../../../routes";
import { sharedFrame } from "../../../../sample/frame";
import { requests, stressRequests } from "../../../../sample/home";
import { HomeTaskReview } from "../../../../sample/home-task-review";
import { readToEnd } from "../../../../sample/story-read-first";
import { requiredFixture } from "../../../../sample/required-fixture";
import {
  intersectSampleRouteScope,
  packageRouteAddress,
  sampleRouteAddress,
  SampleRouteScope,
} from "../../../../sample/sample-destination";
import { contentWritable } from "../../../../sample/space-access";
import { SpaceStoryDestination } from "../../../../sample/space-story-route";
import {
  sampleReader,
  storySpaceMembership,
} from "../../../../sample/story-account";
import { RoutedReader } from "../../../../sample/story-reader";
import { useSpaceStorySession } from "../../../../sample/story-session";
import { FrameWebBase } from "../../../../shell/app-frame";
import type { Verdict } from "./use-task";

const crewGoal = routePath("goal", {
  namespace: world.org.slug,
  space: "crew",
  key: "G-1",
});
const afterRetirement: readonly RouteId[] = [
  "space",
  "tasks",
  "goals",
  "goal",
  "file",
];

type ReviewProps = {
  phone?: boolean;
  requestId?: string;
  retire?: Ref<() => void>;
  withholdGoal?: boolean;
};

function CurrentReview({
  phone = false,
  requestId = "R-35",
  retire,
  withholdGoal,
}: ReviewProps) {
  const base = useContext(FrameWebBase);
  const inherited = useContext(SampleRouteScope);
  const session = useSpaceStorySession();
  const [retired, setRetired] = useState(false);
  const [open, setOpen] = useState(true);
  const [destination, setDestination] = useState<string>();
  const [verdicts, setVerdicts] = useState<
    readonly { verdict: Verdict; version: number }[]
  >([]);
  useImperativeHandle(
    retire,
    () => () => {
      setRetired(true);
    },
    [],
  );
  const signedIn = requiredFixture(
    sampleReader(sharedFrame.viewer, undefined, "crew"),
    "Crew reviewer",
  );
  const access = requiredFixture(
    storySpaceMembership(session, signedIn, "crew"),
    "Crew reviewer membership",
  );
  const request = requiredFixture(
    [...requests, ...stressRequests].find(({ id }) => id === requestId),
    requestId,
  );
  const scope = intersectSampleRouteScope(
    inherited,
    retired
      ? { restrictedTo: afterRetirement }
      : withholdGoal
        ? { restrictedTo: ["task", "file"] }
        : undefined,
  );
  function navigate(address: string) {
    const target = packageRouteAddress(address, scope);
    if (target) setDestination(target.href);
  }
  return (
    <SampleRouteScope.Provider value={scope}>
      <RoutedReader.Provider
        value={{
          viewer: signedIn.viewer,
          signedIn,
          access,
          writable: contentWritable(access),
          spaceId: "crew",
          namespaceHeld: false,
        }}
      >
        {destination ? (
          <SpaceStoryDestination
            href={destination}
            phone={phone}
            signedIn={signedIn}
            session={session}
            navigate={navigate}
            onBack={() => {
              setDestination(undefined);
            }}
          />
        ) : open ? (
          <HomeTaskReview
            request={request}
            session={session}
            phone={phone}
            onClose={() => {
              setOpen(false);
            }}
            onNavigate={(address) => {
              const target = sampleRouteAddress(base, address, scope);
              if (target) navigate(target.href);
            }}
            onVerdict={(verdict, version) => {
              setVerdicts((committed) => [...committed, { verdict, version }]);
            }}
          />
        ) : null}
        <output aria-label="Recorded review decisions">
          {verdicts.length === 0
            ? "No decision recorded"
            : verdicts
                .map(
                  ({ verdict, version }) =>
                    `Version ${String(version)} · ${verdict}`,
                )
                .join("\n")}
        </output>
      </RoutedReader.Provider>
    </SampleRouteScope.Provider>
  );
}

const meta = {
  title: "Spaces/Tasks/Task page/Review sheet",
  component: CurrentReview,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof CurrentReview>;
export default meta;
type Story = StoryObj<typeof meta>;

function followGoal(base: string): NonNullable<Story["play"]> {
  return async ({ canvasElement }) => {
    const document = canvasElement.ownerDocument;
    const page = within(document.body);
    const sheet = within(
      await page.findByRole("dialog", { name: "Review result" }),
    );
    await expect(
      await sheet.findByRole("heading", { name: "Crew FAQ and emails" }),
    ).toBeVisible();
    const goal = await sheet.findByRole("link", { name: "Crew launch" });
    await expect(goal).toHaveAttribute("href", base + crewGoal);
    let intercepted = true;
    function captureNative(event: MouseEvent) {
      intercepted = event.defaultPrevented;
      event.preventDefault();
    }
    document.addEventListener("click", captureNative, { once: true });
    try {
      goal.dispatchEvent(
        new MouseEvent("click", {
          bubbles: true,
          cancelable: true,
          ctrlKey: true,
        }),
      );
    } finally {
      document.removeEventListener("click", captureNative);
    }
    await expect(intercepted).toBe(false);
    await expect(
      sheet.getByRole("heading", { name: "Crew FAQ and emails" }),
    ).toBeVisible();
    await userEvent.click(goal);
    await expect(
      await page.findByRole("heading", { name: "Crew launch" }),
    ).toBeVisible();
    await expect(
      page.queryByRole("dialog", { name: "Review result" }),
    ).not.toBeInTheDocument();
  };
}

export const ReviewSheet: Story = {
  name: "Current result review sheet",
  play: followGoal(""),
};

export const ReviewSheetPhone: Story = {
  name: "Current result review sheet on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  decorators: [
    (View) => (
      <FrameWebBase.Provider value="/rowanfield/crew/files">
        <View />
      </FrameWebBase.Provider>
    ),
  ],
  play: followGoal("/rowanfield/crew/files"),
};

export const ReviewSheetRetired: Story = {
  name: "Current result review retires with its task route",
  async play({ mount, canvasElement }) {
    const retire = createRef<() => void>();
    await mount(<CurrentReview retire={retire} />);
    const page = within(canvasElement.ownerDocument.body);
    const sheet = within(
      await page.findByRole("dialog", { name: "Review result" }),
    );
    await expect(
      await sheet.findByText("How many people can use Crew?", { exact: true }),
    ).toBeVisible();
    const changes = await sheet.findByRole("button", {
      name: /Ask for changes/u,
    });
    await userEvent.click(changes);
    await expect(await sheet.findByRole("textbox")).toBeVisible();
    requiredFixture(retire.current ?? undefined, "Current review scope")();
    await expect(
      await sheet.findByText("We can't open this page"),
    ).toBeVisible();
    await expect(
      sheet.queryByText("How many people can use Crew?", { exact: true }),
    ).not.toBeInTheDocument();
    await expect(sheet.queryByRole("textbox")).not.toBeInTheDocument();
    await expect(
      sheet.queryByRole("button", {
        name: /Looks good|Accept version|Ask for changes|Request changes|Decline/u,
      }),
    ).not.toBeInTheDocument();
    await expect(
      page.getByLabelText("Recorded review decisions"),
    ).toHaveTextContent("No decision recorded");
  },
};

export const AcceptedReviewSurvivesRetirement: Story = {
  name: "Accepted review keeps its original version when task access retires",
  async play({ mount, canvasElement }) {
    const retire = createRef<() => void>();
    await mount(<CurrentReview retire={retire} />);
    const page = within(canvasElement.ownerDocument.body);
    const sheet = within(
      await page.findByRole("dialog", { name: "Review result" }),
    );
    const decision = within(
      await sheet.findByRole("region", { name: "Waiting on you" }),
    );
    const accept = await waitFor(async () => {
      const rest = decision.queryByRole("button", { name: "Read the rest" });
      if (rest) await userEvent.click(rest);
      await readToEnd(sheet);
      return decision.getByRole("button", { name: "Looks good" });
    });
    await userEvent.click(accept);
    requiredFixture(retire.current ?? undefined, "Current review scope")();
    await expect(
      page.getByLabelText("Recorded review decisions").textContent,
    ).toBe("Version 2 · accepted");
  },
};

export const DifferentHomeRequestRefused: Story = {
  name: "A different Home request cannot open the Crew review",
  args: { requestId: "R-102" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const sheet = within(
      await page.findByRole("dialog", { name: "Review result" }),
    );
    await expect(
      await sheet.findByText("We can't open this page"),
    ).toBeVisible();
    await expect(
      sheet.queryByRole("heading", { name: "Crew FAQ and emails" }),
    ).not.toBeInTheDocument();
    await expect(
      sheet.queryByRole("button", {
        name: /Looks good|Accept version|Ask for changes|Request changes|Decline/u,
      }),
    ).not.toBeInTheDocument();
  },
};

export const WithheldReviewGoal: Story = {
  ...ReviewSheetPhone,
  name: "The result review withholds its Goal link",
  args: { phone: true, withholdGoal: true },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const sheet = within(
      await page.findByRole("dialog", { name: "Review result" }),
    );
    await expect(
      await sheet.findByRole("heading", { name: "Crew FAQ and emails" }),
    ).toBeVisible();
    await expect(
      sheet.queryByRole("link", { name: "Crew launch" }),
    ).not.toBeInTheDocument();
  },
};
