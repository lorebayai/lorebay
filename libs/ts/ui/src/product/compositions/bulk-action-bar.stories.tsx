import {
  knowledgeDockEntries,
  knowledgeDockFolders,
} from "../story-data/knowledge-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileText } from "lucide-react";
import {
  DockedExample,
  FilesExample,
  type ReviewEntry,
  type SelectionFile,
} from "../../patterns/bulk-action-bar/bulk-action-bar.examples";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { FileTile } from "../files/file-tile";
import { EntryRow, EntryRowList } from "../knowledge/entry-row";
import { agent, space, world } from "../story-data/world";

const meta = {
  title: "Product/Compositions/BulkActionBar",
  parameters: { layout: "padded" },
  decorators: [
    (Story, { name }) => (
      <main>
        <VisuallyHidden render={<h1 />}>{name}</VisuallyHidden>
        <Story />
      </main>
    ),
  ],
} satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

function renderEntry({ id, name, path }: ReviewEntry) {
  return (
    <EntryRowList>
      <EntryRow href={`#${id}`} name={name} summary={`Knowledge › ${path}`} />
    </EntryRowList>
  );
}

function renderFile({ name, kind, size, by, age }: SelectionFile) {
  return (
    <FileTile
      href={`#${encodeURIComponent(name)}`}
      variant="row"
      name={name}
      kind={kind}
      size={size}
      age={age}
      author={{ name: by, kind: agent(by) ? "agent" : "person" }}
      preview={{ kind: "kind", icon: FileText, extension: kind, size }}
    />
  );
}

export const KnowledgeHealth: Story = {
  render: () => (
    <DockedExample
      source={knowledgeDockEntries}
      availableFolders={knowledgeDockFolders}
      spaceName={space("ops")?.name}
      selectedIds={["vendor-holds", "refund-caps"]}
      renderEntry={renderEntry}
    />
  ),
};
export const Files: Story = {
  render: () => <FilesExample files={world.files} renderFile={renderFile} />,
};
