import { useTranslations } from "#translator";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import css from "./decision.module.css";

/** A pinned decision's review: past its height limit it scrolls by itself, between the question and the actions. */
export function PinnedReview({ children }: { children: ReactNode }) {
  const t = useTranslations();
  const scroller = useRef<HTMLDivElement>(null);
  const [edges, setEdges] = useState({ before: false, after: false });
  const scrolls = edges.before || edges.after;

  function measure() {
    const box = scroller.current;
    if (!box) return;
    const before = box.scrollTop > 1;
    const after = box.scrollHeight - box.clientHeight - box.scrollTop > 1;
    setEdges((previous) =>
      previous.before === before && previous.after === after
        ? previous
        : { before, after },
    );
  }

  useLayoutEffect(() => {
    const box = scroller.current;
    if (!box) return;
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    for (const child of box.children) observer.observe(child);
    return () => {
      observer.disconnect();
    };
  }, []);

  return (
    <div className={css.pinnedReview} data-pinned-review="">
      <div
        ref={scroller}
        className={css.reviewScroll}
        data-before={edges.before || undefined}
        data-after={edges.after || undefined}
        onScroll={measure}
        {...(scrolls && {
          role: "group",
          "aria-label": t("web.tasks.taskReview.resultToReview"),
          tabIndex: 0,
        })}
      >
        {children}
      </div>
    </div>
  );
}
