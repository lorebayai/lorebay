"use client";

import { ArrowUp } from "lucide-react";
import {
  Component,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import styles from "./new-items-pill.module.css";

export type NewItemsRow = {
  id: string;
  content: ReactNode;
};

export type NewItemsPillProps = {
  label: string;
  rows: readonly NewItemsRow[];
  /** Keep arrivals here, newest first, until they can move into the ordinary rows. */
  arrivals?: readonly NewItemsRow[];
  size?: "default" | "tall";
  /** Supply the visible count label and live announcement. */
  countLabel?: (count: number) => string;
  className?: string;
};

const noArrivals: readonly NewItemsRow[] = [];

type ReadingListProps = {
  order: string;
  viewport: RefObject<HTMLDivElement | null>;
  children: ReactNode;
};

type ReadingAnchor = { row: HTMLElement; top: number };

class ReadingList extends Component<ReadingListProps> {
  getSnapshotBeforeUpdate(previous: ReadingListProps): ReadingAnchor | null {
    const box = this.props.viewport.current;
    if (!box || previous.order === this.props.order) return null;
    const top = box.getBoundingClientRect().top;
    for (const row of box.querySelectorAll<HTMLElement>("[data-reading-row]")) {
      if (row.getBoundingClientRect().bottom > top) {
        return { row, top: row.getBoundingClientRect().top - top };
      }
    }
    return null;
  }

  componentDidUpdate(
    _previous: ReadingListProps,
    _state: unknown,
    anchor: ReadingAnchor | null,
  ) {
    const box = this.props.viewport.current;
    if (anchor && box?.contains(anchor.row)) {
      box.scrollTop +=
        anchor.row.getBoundingClientRect().top -
        box.getBoundingClientRect().top -
        anchor.top;
    }
  }

  render() {
    return <div className={styles.list}>{this.props.children}</div>;
  }
}

export function NewItemsPill({
  label,
  rows,
  arrivals = noArrivals,
  size = "default",
  countLabel,
  className,
}: NewItemsPillProps) {
  const t = useTranslations();
  const { number } = useFormats();
  const formatCountLabel =
    countLabel ??
    ((count: number) =>
      t("ui.patterns.newItemsPill.new", {
        count,
        formatted: number(count, { useGrouping: false }),
      }));
  const regionId = useId();
  const viewport = useRef<HTMLDivElement>(null);
  const countControl = useRef<HTMLButtonElement>(null);
  const frame = useRef<number | null>(null);
  const pendingIds = useRef<readonly string[]>([]);
  const [jumping, setJumping] = useState(false);
  const [revealed, setRevealed] = useState<ReadonlySet<string>>(new Set());
  const [cleared, setCleared] = useState<ReadonlySet<string>>(new Set());
  const pending = arrivals.filter(({ id }) => !revealed.has(id));
  const arrivalIds = new Set(arrivals.map(({ id }) => id));
  const visibleRows = [
    ...arrivals,
    ...rows.filter(({ id }) => !arrivalIds.has(id)),
  ];
  const unread = arrivals.some(
    ({ id }) => revealed.has(id) && !cleared.has(id),
  );
  const active = pending.length > 0 && !jumping;

  function reveal() {
    const ids = pendingIds.current;
    if (ids.length > 0)
      setRevealed((previous) => new Set([...previous, ...ids]));
  }

  useLayoutEffect(() => {
    const control = countControl.current;
    if (!control) return;
    // The browser can discard focus once the outgoing control becomes inert.
    if (!active && control.matches(":focus")) {
      viewport.current?.focus({ preventScroll: true });
    }
    control.inert = !active;
  }, [active]);

  useLayoutEffect(() => {
    pendingIds.current = pending.map(({ id }) => id);
  });

  function cancelJump() {
    if (frame.current === null) return;
    cancelAnimationFrame(frame.current);
    frame.current = null;
  }

  useEffect(
    () => () => {
      cancelJump();
    },
    [],
  );

  function onScroll() {
    const box = viewport.current;
    if (!box) return;
    if (pending.length > 0 && box.scrollTop < 2) {
      cancelJump();
      setJumping(false);
      reveal();
    } else if (pending.length === 0 && unread && box.scrollTop > 48) {
      setCleared((previous) => new Set([...previous, ...arrivalIds]));
    }
  }

  function jump() {
    const box = viewport.current;
    if (!box) return;
    cancelJump();
    box.focus({ preventScroll: true });
    const behavior =
      getComputedStyle(box)
        .getPropertyValue("--new-items-pill-jump-behavior")
        .trim() === "instant"
        ? "instant"
        : "smooth";
    box.scrollTo({ top: 0, behavior });
    if (box.scrollTop < 2) {
      reveal();
      return;
    }
    setJumping(true);
    const start = performance.now();
    const wait = (now: number) => {
      if (box.scrollTop < 2 || now - start > 400) {
        if (box.scrollTop >= 2) box.scrollTo({ top: 0, behavior: "instant" });
        frame.current = null;
        setJumping(false);
        reveal();
      } else {
        frame.current = requestAnimationFrame(wait);
      }
    };
    frame.current = requestAnimationFrame(wait);
  }

  const renderedRows = visibleRows.map(({ id, content }) => {
    const arrival = arrivalIds.has(id);
    const open = !arrival || revealed.has(id);
    return (
      <div
        key={`row:${id}`}
        className={arrival ? styles.arrival : styles.row}
        data-open={open}
        inert={!open}
      >
        <div className={styles.fold} data-reading-row={open ? "" : undefined}>
          {arrival && open && !cleared.has(id) && (
            <span className={styles.mark} aria-hidden="true" />
          )}
          {content}
        </div>
      </div>
    );
  });
  const count = pending.length;
  return (
    <div className={cx(styles.root, className)} data-size={size}>
      <button
        ref={countControl}
        type="button"
        className={styles.jump}
        data-active={active}
        aria-controls={regionId}
        onClick={jump}
      >
        <Icon icon={ArrowUp} />
        {formatCountLabel(count)}
      </button>
      <div className={styles.announcement} role="status">
        {count > 0 ? formatCountLabel(count) : ""}
      </div>
      <div
        className={styles.viewport}
        id={regionId}
        ref={viewport}
        tabIndex={0}
        role="region"
        aria-label={label}
        onScroll={onScroll}
      >
        <ReadingList
          order={`${String(arrivals.length)}/${visibleRows.map(({ id }) => `${String(id.length)}:${id}`).join("")}`}
          viewport={viewport}
        >
          {renderedRows}
        </ReadingList>
      </div>
    </div>
  );
}
