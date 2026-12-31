"use client";

import { useTranslations } from "#translator";
import { createRovingFocus, definePrimitive } from "@ui-sdk/core";
import {
  createParts,
  mergeProps,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { cx } from "../../styles/cx";
import styles from "./figure.module.css";

interface MarkOptions {
  initialMark?: string;
}

const marks = definePrimitive({
  name: "figure-marks",
  options: { initialMark: "string" },
  state: ({ initialMark }: MarkOptions) => ({
    initialMark,
    focused: null as string | null,
  }),
  api: (context) => ({
    roving: createRovingFocus(context, {
      slot: "mark",
      key: "focused",
      orientation: () => "both",
      preferred: (mark) => mark.key === context.options().initialMark,
      claims: (state, mark) => state.initialMark === mark.key,
    }),
  }),
  slots: (slot) => ({
    root: slot({ attrs: () => ({ role: "group" }) }),
    mark: slot<{ value: string }>({
      props: { value: "string" },
      attrs: (state, part) => ({
        role: "img",
        tabindex: part.api.roving.tabIndex(state, part),
        "data-figure-mark": "",
      }),
      on: {
        keydown: (event, { el, api }) => {
          if (el) api.roving.keydown(event, el);
        },
      },
      bind: (el, part) => part.api.roving.bind(el, part),
    }),
  }),
});

const parts = createParts(marks, { root: "div", mark: "div" });
const markKeys = new Set([
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "ArrowUp",
  "Home",
  "End",
]);

export type FigureMarkProps = Omit<PartProps<"div">, "className"> & {
  className?: string;
  value: string;
  label: string;
  detail: string;
  /** The mark's accessible name; "<label>: <detail>" when left out. */
  "aria-label"?: string;
};

export function FigureMark({
  value,
  label,
  detail,
  className,
  "aria-label": name,
  ...props
}: FigureMarkProps) {
  const t = useTranslations();
  return (
    <parts.Mark
      {...props}
      value={value}
      className={cx(styles.mark, className)}
      data-figure-label={label}
      data-figure-detail={detail}
      aria-label={name ?? t("ui.patterns.figure.markLabel", { label, detail })}
    />
  );
}

export type FigureMarksProps = MarkOptions &
  Omit<PartProps<"div">, "children" | "className"> & {
    children?: ReactNode;
    className?: string;
    name: string;
    dimNeighbors?: boolean;
  };

function findMark(target: EventTarget | null, host: HTMLDivElement) {
  if (!(target instanceof Element)) return null;
  const mark = target.closest<HTMLElement | SVGElement>("[data-figure-mark]");
  return mark?.closest("[data-figure-marks]") === host ? mark : null;
}

function clippingBounds(host: HTMLElement) {
  const document = host.ownerDocument;
  let left = 0;
  let top = 0;
  let right = document.documentElement.clientWidth;
  let bottom = document.documentElement.clientHeight;
  for (
    let element = host.parentElement;
    element && element !== document.body;
    element = element.parentElement
  ) {
    const style = getComputedStyle(element);
    const bounds = element.getBoundingClientRect();
    if (style.overflowX !== "visible") {
      left = Math.max(left, bounds.left);
      right = Math.min(right, bounds.right);
    }
    if (style.overflowY !== "visible") {
      top = Math.max(top, bounds.top);
      bottom = Math.min(bottom, bounds.bottom);
    }
  }
  return { left, top, right, bottom };
}

export function FigureMarks({
  name,
  initialMark,
  children,
  className,
  dimNeighbors = true,
  ...props
}: FigureMarksProps) {
  const tipRef = useRef<HTMLDivElement>(null);
  const detailRef = useRef<HTMLElement>(null);
  const labelRef = useRef<HTMLSpanElement>(null);
  const [{ mark, instant, dismissed }, setActive] = useState<{
    mark: HTMLElement | SVGElement | null;
    instant: boolean;
    dismissed: boolean;
  }>({ mark: null, instant: false, dismissed: false });

  function show(mark: HTMLElement | SVGElement, instant: boolean) {
    setActive((current) =>
      current.mark === mark && current.instant === instant
        ? current
        : { mark, instant, dismissed: false },
    );
  }

  function hide() {
    setActive((current) =>
      current.mark ? { ...current, mark: null } : current,
    );
  }

  function dismiss() {
    setActive((current) =>
      current.mark ? { ...current, mark: null, dismissed: true } : current,
    );
  }

  useLayoutEffect(() => {
    const tip = tipRef.current;
    const host = tip?.parentElement;
    const detail = detailRef.current;
    const label = labelRef.current;
    if (!host || !mark || !detail || !label) return;
    mark.setAttribute("data-figure-active", "");

    const position = () => {
      if (!host.contains(mark)) {
        hide();
        return;
      }
      const anchor = mark.querySelector("[data-figure-anchor]") ?? mark;
      const bounds = host.getBoundingClientRect();
      const target = anchor.getBoundingClientRect();
      const clip = clippingBounds(host);
      const gap = 4;
      tip.style.maxWidth = `${String(Math.max(1, clip.right - clip.left - 2 * gap))}px`;
      const half = tip.offsetWidth / 2;
      const low = clip.left + half + gap;
      const high = clip.right - half - gap;
      const x =
        low > high
          ? (low + high) / 2
          : Math.min(high, Math.max(low, target.left + target.width / 2));
      tip.style.left = `${String(x - bounds.left)}px`;
      const offset = Number.parseFloat(
        getComputedStyle(tip).getPropertyValue("--tip-offset"),
      );
      const height = tip.offsetHeight;
      const minTop = clip.top + gap;
      const maxTop = clip.bottom - gap - height;
      const above = target.top - offset - height;
      const below = above < minTop;
      const preferredTop = below ? target.top + offset : above;
      const top = Math.max(minTop, Math.min(maxTop, preferredTop));
      const origin = below ? top - offset : top + height + offset;
      tip.style.top = `${String(origin - bounds.top)}px`;
      tip.toggleAttribute("data-below", below);
    };
    const update = () => {
      const value = mark.dataset.figureDetail ?? "";
      const title = mark.dataset.figureLabel ?? "";
      if (detail.textContent !== value) detail.textContent = value;
      if (label.textContent !== title) label.textContent = title;
      position();
    };
    update();
    const resize = new ResizeObserver(position);
    resize.observe(host);
    resize.observe(tip);
    resize.observe(mark.querySelector("[data-figure-anchor]") ?? mark);
    const mutation = new MutationObserver(update);
    mutation.observe(host, { childList: true, subtree: true });
    mutation.observe(mark, {
      attributes: true,
      attributeFilter: ["data-figure-label", "data-figure-detail"],
    });
    const onEscape = (event: KeyboardEvent) => {
      if (
        event.key === "Escape" &&
        !event.isComposing &&
        !event.defaultPrevented
      )
        dismiss();
    };
    host.ownerDocument.addEventListener("keydown", onEscape);
    return () => {
      resize.disconnect();
      mutation.disconnect();
      host.ownerDocument.removeEventListener("keydown", onEscape);
      mark.removeAttribute("data-figure-active");
    };
  }, [mark]);

  const behavior: ComponentProps<typeof parts.Root> = {
    onPointerOver(event) {
      if (event.pointerType !== "mouse" && event.pointerType !== "pen") return;
      if (dismissed) return;
      const mark = findMark(event.target, event.currentTarget);
      if (mark) show(mark, false);
    },
    onPointerMove(event) {
      if (!dismissed || event.pointerType === "touch") return;
      const mark = findMark(event.target, event.currentTarget);
      if (mark) show(mark, false);
      else setActive((current) => ({ ...current, dismissed: false }));
    },
    onPointerLeave(event) {
      if (event.pointerType === "touch") return;
      const focus = findMark(
        event.currentTarget.ownerDocument.activeElement,
        event.currentTarget,
      );
      if (focus?.matches(":focus-visible") && !dismissed) {
        show(focus, true);
      } else hide();
    },
    onClick(event) {
      const mark = findMark(event.target, event.currentTarget);
      if (mark) show(mark, true);
    },
    onFocus(event) {
      const mark = findMark(event.target, event.currentTarget);
      if (mark) show(mark, true);
    },
    onBlur(event) {
      if (!event.currentTarget.contains(event.relatedTarget)) hide();
    },
    onKeyDown(event) {
      if (event.key === "Escape" && !event.nativeEvent.isComposing && mark) {
        event.stopPropagation();
        dismiss();
      }
      if (
        markKeys.has(event.key) &&
        event.target === event.currentTarget.ownerDocument.activeElement
      ) {
        const current = findMark(event.target, event.currentTarget);
        if (current) show(current, true);
      }
    },
  };

  return (
    <parts.Root
      {...mergeProps(behavior, props)}
      initialMark={initialMark}
      aria-label={name}
      className={cx(styles.marks, className)}
      data-figure-marks=""
      data-dim={dimNeighbors || undefined}
      data-active={mark ? "" : undefined}
      data-instant={instant ? "" : undefined}
    >
      {children}
      <div ref={tipRef} className={styles.tip} aria-hidden="true">
        <b ref={detailRef} dir="auto" />
        <span ref={labelRef} dir="auto" />
      </div>
    </parts.Root>
  );
}
