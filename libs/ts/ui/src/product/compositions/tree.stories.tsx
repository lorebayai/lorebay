import { knowledgeTree } from "../story-data/knowledge-examples";
import { recentWork } from "../story-data/work-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronDown,
  FileText,
  Folder,
  House,
  Inbox,
  Layers,
  Newspaper,
  Search,
  UserRound,
  Wrench,
} from "lucide-react";
import { Breadcrumb } from "../../patterns/breadcrumb";
import { Icon } from "../../icon";
import { Badge } from "../../primitives/badge";
import type { TreeNode } from "../../primitives/tree";
import { world } from "../story-data/world";
import { Tile } from "../../primitives/tile";
import {
  DrillInExample,
  TreeExample,
  type TreeExampleState,
} from "../../primitives/tree/tree-examples";
import { StatusLabel } from "../shared/status-label";
import styles from "../../primitives/tree/tree-stories.module.css";

const meta = { title: "Product/Compositions/Tree" } satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

const stale = <StatusLabel object="knowledge" state="stale" />;
type SampleNode = (typeof knowledgeTree.standard)[number];
function treeNodes(entries: readonly SampleNode[]): TreeNode[] {
  return entries.map((record) => ({
    value: record.id,
    label: record.title,
    icon: record.children ? Folder : FileText,
    count: record.children?.length,
    children: record.children && treeNodes(record.children),
    annotation: record.stale ? stale : undefined,
  }));
}

const sections = ["Overview", "Goals", "Tasks", "Knowledge", "Files", "Feed"];
const tabs = [
  { label: "Home", icon: House },
  { label: "Inbox", icon: Inbox },
  { label: "Feed", icon: Newspaper },
  { label: "Spaces", icon: Layers },
  { label: "Me", icon: UserRound },
];

function SpaceHeading() {
  return (
    <div aria-hidden="true">
      <div className={styles.space}>
        <Tile icon={Wrench} size="phone" tone="tint-1" />
        <div className={styles.identity}>
          <strong>
            {recentWork.goalSpace.name} <Icon icon={ChevronDown} />
          </strong>
          <span>{world.org.name}</span>
        </div>
        <span className={styles.search}>
          <Icon icon={Search} size="md" />
        </span>
      </div>
      <div className={styles.sections}>
        {sections.map((label) => (
          <span key={label} data-active={label === "Knowledge" || undefined}>
            {label}
          </span>
        ))}
      </div>
    </div>
  );
}

function SpaceTabs() {
  return (
    <div className={styles.tabs} aria-hidden="true">
      {tabs.map(({ label, icon }) => (
        <span
          className={styles.tab}
          data-active={label === "Spaces" || undefined}
          key={label}
        >
          <Icon icon={icon} size="md" />
          {label}
          {label === "Inbox" && <Badge count={3} size="sm" placement="phone" />}
        </span>
      ))}
    </div>
  );
}

function knowledge(state?: TreeExampleState): Story {
  return {
    render: () => (
      <TreeExample
        state={state}
        rootContext={{
          label: recentWork.goalSpace.name,
          href: `/${world.org.slug}/${recentWork.goalSpace.id}`,
        }}
        source={treeNodes(
          state === "empty"
            ? knowledgeTree.empty
            : state === "worst"
              ? knowledgeTree.worst
              : knowledgeTree.standard,
        )}
        stale={stale}
        renderBreadcrumb={(trail) => (
          <div className={styles.crumb}>
            <Breadcrumb
              className={styles.desktopCrumb}
              ancestors={trail.slice(0, -1)}
              current={trail.at(-1)?.label ?? "Knowledge"}
            />
          </div>
        )}
      />
    ),
  };
}

export const Knowledge = knowledge();
export const KnowledgeWorstCase = knowledge("worst");
export const KnowledgeEmpty = knowledge("empty");
export const KnowledgeLoading = knowledge("loading");

export const KnowledgeOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <DrillInExample
      source={treeNodes(knowledgeTree.standard)}
      stale={stale}
      chromeBefore={<SpaceHeading />}
      chromeAfter={<SpaceTabs />}
    />
  ),
};
