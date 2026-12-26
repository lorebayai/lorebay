import type { Meta, StoryObj } from "@storybook/react-vite";
import { Wrench } from "lucide-react";
import { useState } from "react";
import {
  WidgetGrid,
  type WidgetGridConflict,
  type WidgetGridProps,
  type WidgetGridValue,
} from "../../patterns/widget-grid";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Tile } from "../../primitives/tile";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";
import {
  BoardGallery,
  boardSpaces,
  boardTemplates,
  homeLayout,
  opsLatestLayout,
  opsLayout,
  opsSpace,
  useBoardWidgets,
} from "./widget-grid.fixtures";
import styles from "./widget-grid.stories.module.css";

const meta = {
  title: "Product/Compositions/WidgetGrid",
  decorators: [
    (Story) => (
      <div className={styles.stage}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const viewer = world.me.name.split(" ")[0];
const requestCount = world.requests.length;
const offTrackCount = world.goals.filter(({ state }) => state === "off").length;
const offTrack =
  offTrackCount === 1
    ? "One goal is off track."
    : `${String(offTrackCount)} goals are off track.`;
const priya = world.people.find(({ id }) => id === "priya");
if (!priya)
  throw new Error("The widget grid sample requires a person from the cast.");

function SavedPhone({
  value,
  widgets,
}: Pick<WidgetGridProps, "value" | "widgets">) {
  const phoneWidgets = Object.fromEntries(
    Object.entries(widgets).map(([id, widget]) => [
      id,
      widget && {
        ...widget,
        render: (...[item, context]: Parameters<typeof widget.render>) => {
          const frameProps = {
            ...context.frameProps,
            "aria-label": `${widget.title}, saved phone layout`,
          };
          return widget.render(item, { ...context, frameProps });
        },
      },
    ]),
  );
  return (
    <div className={styles.phone} data-saved-phone="">
      <PhoneStoryShell>
        <WidgetGrid
          className={styles.phoneGrid}
          variant="phone"
          value={value}
          widgets={phoneWidgets}
          spaces={boardSpaces}
        />
      </PhoneStoryShell>
    </div>
  );
}

function HomeBoard({
  editing = false,
  phoneOnly = false,
}: {
  editing?: boolean;
  phoneOnly?: boolean;
}) {
  const [value, setValue] = useState(homeLayout);
  const { widgets, groups, feedback } = useBoardWidgets("home");

  if (phoneOnly) return <SavedPhone value={value} widgets={widgets} />;

  return (
    <>
      <article aria-label="Home board">
        <WidgetGrid
          title={`Hello, ${viewer ?? ""}`}
          description={
            <>
              <strong>{requestCount} wait on you.</strong> {offTrack}
            </>
          }
          value={value}
          widgets={widgets}
          spaces={boardSpaces}
          templates={boardTemplates.home}
          onChange={setValue}
          defaultEditing={editing}
          compactOnNarrow={false}
          feedback={feedback}
          renderGallery={(board) => (
            <BoardGallery board={board} context="home" groups={groups} />
          )}
        />
      </article>
      <div className={styles.savedPhone}>
        <p className={styles.caption}>
          On a phone: the saved order, each widget in its compact form
        </p>
        <SavedPhone value={value} widgets={widgets} />
      </div>
    </>
  );
}

export const Home: Story = {
  render: () => <HomeBoard />,
};

export const EditHome: Story = {
  render: () => <HomeBoard editing />,
};

const conflict: WidgetGridConflict = {
  author: priya.name,
  message: "Priya changed the layout 2 minutes ago.",
  seeLabel: "See theirs",
  avatar: (
    <Avatar size="sm" aria-hidden="true">
      <AvatarFallback>{priya.initial}</AvatarFallback>
    </Avatar>
  ),
  latest: opsLatestLayout,
};

function OpsBoard({ editing = false }: { editing?: boolean }) {
  const [value, setValue] = useState(opsLayout);
  const [published, setPublished] = useState(opsLatestLayout);
  const [homeWidgets, setHomeWidgets] = useState<readonly string[]>([]);
  const { widgets, groups, feedback } = useBoardWidgets(
    "overview",
    (title, notify) => {
      if (homeWidgets.includes(title)) return;
      setHomeWidgets([...homeWidgets, title]);
      notify(`Added ${title} to your Home`, () => {
        setHomeWidgets((current) =>
          current.filter((widget) => widget !== title),
        );
      });
    },
  );

  return (
    <>
      <WidgetGrid
        context="overview"
        spaceName={opsSpace.name}
        title={
          <span className={styles.spaceTitle}>
            <Tile className={styles.spaceTile} icon={Wrench} />
            {opsSpace.name}
          </span>
        }
        description={`${String(opsSpace.people)} people · ${String(opsSpace.agents)} agents`}
        value={value}
        widgets={widgets}
        templates={boardTemplates.overview}
        onChange={setValue}
        onSave={(next, { base, overwrite }) => {
          if (
            base.revision !== published.revision &&
            overwrite?.latest.revision !== published.revision
          ) {
            return {
              status: "conflict",
              conflict: { ...conflict, latest: published },
            };
          }
          const saved: WidgetGridValue = {
            ...next,
            revision: Number(published.revision) + 1,
          };
          setPublished(saved);
          return { status: "saved", value: saved };
        }}
        defaultEditing={editing}
        compactOnNarrow={false}
        feedback={feedback}
        renderGallery={(board) => (
          <BoardGallery board={board} context="overview" groups={groups} />
        )}
      />
      <VisuallyHidden role="status">
        {homeWidgets.length > 0
          ? `Added to your Home: ${homeWidgets.join(", ")}`
          : ""}
      </VisuallyHidden>
    </>
  );
}

export const Overview: Story = {
  render: () => <OpsBoard />,
};

export const OverviewConflict: Story = {
  render: () => <OpsBoard editing />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const save = canvasElement.querySelector<HTMLElement>("[data-grid-save]");
    if (!save) throw new Error("Expected save layout button");
    await userEvent.click(save);
    await canvas.findByRole("alert");
  },
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
  render: () => <HomeBoard phoneOnly />,
};
