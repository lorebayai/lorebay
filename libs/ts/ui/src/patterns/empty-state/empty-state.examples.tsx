import { ListChecks } from "lucide-react";
import { useState } from "react";
import { Card } from "../../primitives/card";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../primitives/segmented-control";
import { Skeleton } from "../../primitives/skeleton";
import { Tray, TrayHeader } from "../../primitives/tray";
import { EmptyState, type EmptyStateProps } from "./empty-state";
import styles from "./empty-state-stories.module.css";

const loadingLineWidths = [
  { title: "58%", detail: "46%" },
  { title: "42%", detail: "60%" },
  { title: "70%", detail: "38%" },
];

function LoadingTasks() {
  return (
    <div className={styles.loading} role="status" aria-label="Loading tasks">
      {loadingLineWidths.map(({ title, detail }) => (
        <div className={styles.previewRow} key={title}>
          <Skeleton className={styles.statusShape} />
          <div className={styles.previewText}>
            <Skeleton className={styles.titleShape} style={{ width: title }} />
            <Skeleton
              className={styles.detailShape}
              style={{ width: detail }}
            />
          </div>
          <Skeleton className={styles.ageShape} />
        </div>
      ))}
    </div>
  );
}

export function FirstUseExample({
  initialState = "demo",
  ...args
}: EmptyStateProps & { initialState?: "demo" | "loading" }) {
  const [state, setState] = useState<string>(initialState);
  return (
    <div className={styles.firstUseExample}>
      <SegmentedControl
        className={styles.stateSwitch}
        aria-label="State"
        value={state}
        onValueChange={(value) => {
          setState(value ?? "demo");
        }}
      >
        <SegmentedControlItem className={styles.stateOption} value="demo">
          Demo
        </SegmentedControlItem>
        <SegmentedControlItem className={styles.stateOption} value="loading">
          Loading
        </SegmentedControlItem>
      </SegmentedControl>
      <Tray className={styles.firstUseFrame} data-testid="empty-state-preview">
        <TrayHeader
          className={styles.firstUseHeader}
          icon={ListChecks}
          heading={<h2>Tasks</h2>}
        />
        <Card className={styles.firstUseCard} size="tight">
          {state === "loading" ? <LoadingTasks /> : <EmptyState {...args} />}
        </Card>
      </Tray>
    </div>
  );
}
