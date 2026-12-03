import { Coins, Folder, Target } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Meter, MeterIndicator, MeterTrack } from "../../primitives/meter";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../primitives/segmented-control";
import { Skeleton } from "../../primitives/skeleton";
import { Tray, TrayHeader } from "../../primitives/tray";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { ErrorState } from "./error-state";
import styles from "./error-state-stories.module.css";

const widgetStates = {
  failed: "Failed",
  again: "Failed again",
  loading: "Loading",
  loaded: "Loaded",
};
type WidgetState = keyof typeof widgetStates;

function Spend({ state, retry }: { state: WidgetState; retry: () => void }) {
  switch (state) {
    case "loading":
      return (
        <div className={styles.skeletons}>
          <Skeleton className={styles.valueSkeleton} />
          <Skeleton className={styles.labelSkeleton} />
          <Skeleton className={styles.meterSkeleton} />
        </div>
      );
    case "loaded":
      return (
        <div className={styles.loaded}>
          <p className={styles.amount}>
            <strong>$684</strong> <span>of the $1,200 goal budget</span>
          </p>
          <Meter value={57} aria-label="Goal budget used">
            <MeterTrack className={styles.spendTrack}>
              <MeterIndicator />
            </MeterTrack>
          </Meter>
        </div>
      );
    default:
      return (
        <ErrorState
          title={
            state === "again"
              ? "Still couldn't load Spend. Try again in a minute."
              : "Couldn't load Spend."
          }
          action={
            <Button size="sm" onClick={retry}>
              Retry
            </Button>
          }
        />
      );
  }
}

export function WidgetExample({
  initialState = "failed",
  goals,
  files,
}: {
  initialState?: WidgetState;
  goals?: ReactNode;
  files?: ReactNode;
}) {
  const [state, setState] = useState(initialState);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const spend = useRef<HTMLDivElement>(null);

  useEffect(
    () => () => {
      clearTimeout(timer.current);
    },
    [],
  );

  function retry() {
    clearTimeout(timer.current);
    spend.current?.focus();
    setState("loading");
    timer.current = setTimeout(() => {
      setState("loaded");
    }, 1600);
  }

  const buttons = (
    <SegmentedControl
      className={styles.switcher}
      aria-label="Spend widget"
      value={state}
      onValueChange={(value) => {
        if (!value || !Object.hasOwn(widgetStates, value)) return;
        clearTimeout(timer.current);
        setState(value as WidgetState);
      }}
    >
      {(Object.keys(widgetStates) as WidgetState[]).map((value) => (
        <SegmentedControlItem
          key={value}
          value={value}
          onClick={() => {
            clearTimeout(timer.current);
          }}
        >
          {widgetStates[value]}
        </SegmentedControlItem>
      ))}
    </SegmentedControl>
  );

  return (
    <div className={styles.widgetExample}>
      {buttons}
      <div className={styles.widgets} data-story-part="widgets">
        <Tray>
          <TrayHeader icon={Target} heading={<h2>Goals</h2>} />
          <Card className={styles.sheet} size="tight">
            {goals ?? (
              <ul className={styles.sample}>
                <li>Crew launch</li>
                <li>Vendor payments</li>
              </ul>
            )}
          </Card>
        </Tray>
        <Tray>
          <TrayHeader icon={Coins} heading={<h2>Spend</h2>} />
          <Card
            className={styles.sheet}
            size="tight"
            role="group"
            aria-label="Spend"
            ref={spend}
            tabIndex={-1}
            data-story-part="spend"
          >
            <VisuallyHidden role="status">
              {state === "loading"
                ? "Loading Spend"
                : state === "loaded"
                  ? "Spend loaded"
                  : ""}
            </VisuallyHidden>
            <Spend state={state} retry={retry} />
          </Card>
        </Tray>
        <Tray>
          <TrayHeader icon={Folder} heading={<h2>Files</h2>} />
          <Card className={styles.sheet} size="tight">
            {files ?? (
              <ul className={styles.sample}>
                <li>tidewater-invoice-oct.pdf</li>
                <li>Q4-forecast.xlsx</li>
              </ul>
            )}
          </Card>
        </Tray>
      </div>
    </div>
  );
}
