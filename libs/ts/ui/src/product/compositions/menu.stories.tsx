import { longOrganization, scenarioPeople } from "../story-data/scenario-cast";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  RowActionsExample,
  ViewOptionsExample,
  type RecentWorkItem,
  type RowActionsExampleProps,
} from "../../primitives/menu/menu.examples";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { CheckPips } from "../goals/check-pips";
import { StatusLabel } from "../shared/status-label";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { space, world } from "../story-data/world";
import styles from "./interactive-phone-stories.module.css";

const fixture = world.goals.find(({ name }) => name === "Vendor payments");
if (!fixture) throw new Error("The menu requires a sample goal.");

const recentWork: RecentWorkItem[] = [
  ...world.goals.map(({ name, space: id, checks }): RecentWorkItem => {
    const last = Math.max(
      ...checks.flatMap((check) =>
        "when" in check && check.when ? [Number(check.when.split(" ")[1])] : [],
      ),
    );
    return {
      kind: "goal",
      title: name,
      space: space(id)?.name ?? id,
      age: last >= 20 ? `${String(21 - last)} d` : `Nov ${String(last)}`,
    };
  }),
  ...world.tasks
    .filter(({ age }) => age)
    .map(({ key, title, space: id, age }): RecentWorkItem => ({
      kind: "task",
      title,
      taskKey: key,
      space: space(id)?.name ?? id,
      age,
    })),
  ...world.knowledge.map(({ title, space: id, updated }): RecentWorkItem => ({
    kind: "knowledge",
    title,
    space: space(id)?.name ?? id,
    age: updated,
  })),
  ...world.files.map(({ name, age, space: id }): RecentWorkItem => ({
    kind: "file",
    title: name,
    space: space(id)?.name ?? id,
    age,
  })),
];

function GoalActions(props: RowActionsExampleProps) {
  return (
    <RowActionsExample
      owner={fixture?.owner}
      goal={fixture?.name}
      space={fixture && space(fixture.space)?.name}
      url={
        fixture &&
        `https://lorebay.example.com/${world.org.slug}/${fixture.space}/goals/${fixture.key}`
      }
      alternateOrganization={longOrganization.name}
      status={<StatusLabel object="goal" state="risk" />}
      progress={
        <CheckPips
          name={fixture?.name ?? "Vendor payments"}
          checks={fixture?.checks ?? []}
          agent={fixture?.agent}
        />
      }
      {...props}
    />
  );
}

const meta = {
  title: "Product/Compositions/Menu",
  component: GoalActions,
} satisfies Meta<typeof GoalActions>;

export default meta;
type Story = StoryObj<typeof meta>;

export const RowActions: Story = {};
export const ViewOptions: Story = {
  render: () => <ViewOptionsExample work={recentWork} />,
};
export const OnPhone: Story = {
  args: { presentation: "sheet" },
  render: (args) => (
    <GoalActions
      {...args}
      renderFrame={(body) => (
        <div className={styles.frame} data-context="menu">
          <PhoneStoryShell space="ops" section="Goals">
            <VisuallyHidden render={<h1 />}>Ops & support</VisuallyHidden>
            {body}
          </PhoneStoryShell>
        </div>
      )}
    />
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
};
export const WorstCase: Story = {
  args: { owner: scenarioPeople.maximiliana.name, worst: true },
};
