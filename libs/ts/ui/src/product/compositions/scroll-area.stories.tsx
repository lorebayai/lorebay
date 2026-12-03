import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileSpreadsheet, FileText, Image, Presentation } from "lucide-react";
import type { ComponentProps } from "react";
import { ScrollAreaItem } from "../../primitives/scroll-area";
import {
  phoneGlobals,
  RecentFilesShelf,
} from "../../primitives/scroll-area/scroll-area-story-layout";
import { FileTile } from "../files/file-tile";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { agent, world } from "../story-data/world";

const meta = { title: "Product/Compositions/ScrollArea" } satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

const icons = {
  PDF: FileText,
  Sheet: FileSpreadsheet,
  Keynote: Presentation,
  CSV: FileSpreadsheet,
  Markdown: FileText,
  Image,
};

function FileShelf({
  worst = false,
  ...props
}: Omit<ComponentProps<typeof RecentFilesShelf>, "children"> & {
  worst?: boolean;
}) {
  return (
    <RecentFilesShelf {...props}>
      {world.files.map((file) => {
        const name =
          worst && file.kind === "PDF"
            ? "q4-vendor-payments-reconciliation-final-final-v7-signed.pdf"
            : worst && file.kind === "Keynote"
              ? "crew-launch-kit-americas-emea-apac-2026.key"
              : file.name;
        const by =
          worst && file.by === "Dana Brooks"
            ? "Maximiliana Oyelaran-Featherstonehaugh"
            : file.by;
        const identity = agent(file.by);
        return (
          <ScrollAreaItem render={<li />} key={file.name}>
            <FileTile
              name={name}
              href={`#${encodeURIComponent(file.name)}`}
              kind={file.kind}
              age={file.age}
              size={file.size}
              author={{ kind: identity ? "agent" : "person", name: by }}
              preview={{
                kind: "kind",
                icon: icons[file.kind],
                extension: file.kind,
                size: file.size,
              }}
            />
          </ScrollAreaItem>
        );
      })}
    </RecentFilesShelf>
  );
}

export const Peek: Story = { render: () => <FileShelf /> };
export const OnPhone: Story = {
  globals: phoneGlobals,
  render: () => (
    <PhoneStoryShell tab="Home">
      <FileShelf phone embedded />
    </PhoneStoryShell>
  ),
};
export const ShowAll: Story = { render: () => <FileShelf initiallyExpanded /> };
export const ArrowsStart: Story = {
  render: () => <FileShelf variant="arrows" />,
};
export const ArrowsMiddle: Story = {
  render: () => <FileShelf variant="arrows" position="middle" />,
};
export const ArrowsEnd: Story = {
  render: () => <FileShelf variant="arrows" position="end" />,
};
export const WorstCase: Story = { render: () => <FileShelf worst /> };
