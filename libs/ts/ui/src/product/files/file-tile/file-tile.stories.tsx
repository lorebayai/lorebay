"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { ChevronRight } from "lucide-react";
import { useState, type MouseEventHandler, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Breadcrumb } from "../../../patterns/breadcrumb";
import { Card } from "../../../primitives/card";
import { Link } from "../../../primitives/link";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import {
  createToaster,
  Toast,
  ToastClose,
  ToastRegion,
  ToastTitle,
} from "../../../primitives/toast";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { space } from "../../story-data/world";
import { FileStackCard } from "../file-stack-card";
import { stackExamples } from "../file-stack-card/file-stack-card.fixtures";
import { LinkLine } from "../link-card";
import { longDocument, pullRequest } from "../link-card/link-card.fixtures";
import { FileTile, type FileTileProps } from ".";
import styles from "./file-tile.stories.module.css";
import {
  fileStates,
  supportingFiles,
  taskFiles,
  worstFiles,
  worstSupportingFiles,
  worstTask,
  type ExampleFile,
} from "./file-tile.fixtures";

const meta = {
  title: "Product/Files/FileTile",
  component: FileTile,
  parameters: { layout: "padded" },
} satisfies Meta<typeof FileTile>;

export default meta;
type Story = StoryObj;

type Tell = (title: string) => void;

function fileWithFeedback(file: FileTileProps, tell: Tell): FileTileProps {
  const { size } = file;
  return {
    ...file,
    href: `#file-${encodeURIComponent(file.name)}`,
    onClick: (event) => {
      event.preventDefault();
      tell(`Opens ${file.name}.`);
    },
    onDownload: () => {
      tell(
        size
          ? `Downloading ${file.name}, ${size}.`
          : `Downloading ${file.name}.`,
      );
    },
  };
}

function Scene({ children }: { children: (tell: Tell) => ReactNode }) {
  const [toaster] = useState(() => createToaster());
  return (
    <div className={styles.stage}>
      {children((title) => {
        toaster(title);
      })}
      <ToastRegion toaster={toaster}>
        {() => (
          <Toast>
            <ToastTitle />
            <ToastClose />
          </Toast>
        )}
      </ToastRegion>
    </div>
  );
}

function Sample({
  file,
  tell,
  row = false,
}: {
  file: ExampleFile;
  tell: Tell;
  row?: boolean;
}) {
  return (
    <FileTile
      {...fileWithFeedback(file, tell)}
      variant={row ? "row" : "tile"}
    />
  );
}

const ops = space("research")?.name ?? "Customer research";
const taskViews = [
  ["task", "On T-41"],
  ["states", "Every state"],
  ["worst", "Worst case"],
] as const;
type TaskView = (typeof taskViews)[number][0];

function Supporting({
  worst,
  initialOpen,
  tell,
}: {
  worst: boolean;
  initialOpen: boolean;
  tell: Tell;
}) {
  const [open, setOpen] = useState(initialOpen);
  const supporting = worst ? worstSupportingFiles : supportingFiles;
  return (
    <details
      className={styles.supporting}
      open={initialOpen}
      onToggle={(event) => {
        setOpen(event.currentTarget.open);
      }}
    >
      <summary>
        <Icon icon={ChevronRight} />
        {worst ? "+1,284 supporting" : "+6 supporting"}
      </summary>
      <div className={styles.supportingFiles} inert={!open}>
        {supporting.map((file) => (
          <Sample key={file.name} file={file} tell={tell} row />
        ))}
        {worst && (
          <Link
            href="#files"
            onClick={(event) => {
              event.preventDefault();
              tell("Opens Files.");
            }}
          >
            Show all 1,284 in Files <Icon icon={ChevronRight} />
          </Link>
        )}
      </div>
    </details>
  );
}

function TaskFiles({
  worst = false,
  phone = false,
  supportingOpen = false,
  tell,
}: {
  worst?: boolean;
  phone?: boolean;
  supportingOpen?: boolean;
  tell: Tell;
}) {
  const [first, ...files] = worst ? worstFiles : taskFiles;
  const heading = worst ? worstTask : "T-41 Refunds batch 3";
  const stack = worst ? stackExamples.worst : stackExamples.receipts;
  const body = (
    <section
      className={phone ? styles.phoneBody : styles.taskBody}
      aria-label="Files and links"
    >
      <header className={styles.taskHeading}>
        <h2>Files and links</h2>
        <span>{worst ? "1,284 files · 41 links" : "15 files · 1 link"}</span>
      </header>
      <div className={styles.grid}>
        {first && <Sample file={first} tell={tell} />}
        <FileStackCard
          {...stack}
          files={stack.files.map((file) => fileWithFeedback(file, tell))}
          presentation="inline"
          onClick={(event) => {
            if (
              event.target instanceof Element &&
              event.target.closest('a[href="#all-files"]')
            ) {
              event.preventDefault();
              tell(
                `Opens all ${stack.files.length.toLocaleString("en-US")} ${stack.name}.`,
              );
            }
          }}
        />
        {files.map((file) => (
          <Sample key={file.name} file={file} tell={tell} />
        ))}
      </div>
      <LinkLine link={worst ? longDocument.link : pullRequest.link} />
      <Supporting worst={worst} initialOpen={supportingOpen} tell={tell} />
    </section>
  );
  return phone ? (
    <div className={styles.phone}>
      <PhoneStoryShell
        push={{
          back: "Tasks",
          title: "T-41",
          onBack: () => {
            tell("Opens Tasks.");
          },
        }}
      >
        {body}
      </PhoneStoryShell>
    </div>
  ) : (
    <Card className={styles.pane}>
      <header className={styles.taskPath}>
        <Breadcrumb
          ancestors={[
            { label: ops, href: "#research" },
            { label: "Tasks", href: "#tasks" },
          ]}
          current={heading}
        />
      </header>
      {body}
    </Card>
  );
}

function States({ tell }: { tell: Tell }) {
  const openVersion: MouseEventHandler<HTMLDivElement> = (event) => {
    if (
      event.target instanceof HTMLElement ||
      event.target instanceof SVGElement
    ) {
      if (event.target.closest('a[href="#version-v4"]')) {
        event.preventDefault();
        tell("Opens v4 of tidewater-invoice-oct.pdf.");
      }
    }
  };
  return (
    <div className={styles.states} onClick={openVersion}>
      {fileStates.map(([label, file]) => (
        <div key={file.name} className={styles.state}>
          <span className={styles.stateLabel}>{label}</span>
          <Sample file={file} tell={tell} />
        </div>
      ))}
    </div>
  );
}

function Miniature({ initial = "task" }: { initial?: TaskView }) {
  const [view, setView] = useState<TaskView>(initial);
  return (
    <Scene>
      {(tell) => (
        <>
          <SegmentedControl
            aria-label="State"
            value={view}
            onValueChange={(value) => {
              const selected = taskViews.find(([key]) => key === value);
              if (selected) setView(selected[0]);
            }}
          >
            {taskViews.map(([value, name]) => (
              <SegmentedControlItem key={value} value={value}>
                {name}
              </SegmentedControlItem>
            ))}
          </SegmentedControl>
          {view === "states" ? (
            <States tell={tell} />
          ) : (
            <TaskFiles key={view} worst={view === "worst"} tell={tell} />
          )}
        </>
      )}
    </Scene>
  );
}

export const MiniatureTile: Story = { render: () => <Miniature /> };
export const EveryState: Story = {
  render: () => <Miniature initial="states" />,
};
export const WorstCase: Story = { render: () => <Miniature initial="worst" /> };
export const SupportingRows: Story = {
  render: () => (
    <Scene>{(tell) => <TaskFiles supportingOpen tell={tell} />}</Scene>
  ),
};
export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Scene>{(tell) => <TaskFiles phone tell={tell} />}</Scene>,
};
export const SupportingRowsOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <Scene>{(tell) => <TaskFiles phone supportingOpen tell={tell} />}</Scene>
  ),
};

function NothingToOpen() {
  const preview = { kind: "pdf", draw: "doc", title: "", sub: "" } as const;
  return (
    <div>
      <FileTile
        plain
        draft
        variant="row"
        name="support-macros.md"
        preview={preview}
      />
      <FileTile
        plain
        variant="row"
        name="plan-limits.csv"
        kind="Spreadsheet"
        size="12 KB"
        age="2 h"
        preview={preview}
      />
    </div>
  );
}

export const NothingToOpenRows: Story = { render: () => <NothingToOpen /> };
export const NothingToOpenRowsOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <NothingToOpen />,
};
