"use client";

import { useTranslations } from "#translator";
import {
  motionDuration,
  motionReduced,
  observeMotionReduction,
} from "../../../../shell/list-motion";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import css from "./task-fold.module.css";

type FoldState = Pick<
  ComponentProps<typeof Disclosure>,
  "defaultOpen" | "open" | "onOpenChange"
>;

export function TaskFoldLabel({
  label,
  leading,
  count,
}: {
  label: ReactNode;
  leading?: ReactNode;
  count?: number;
}) {
  const t = useTranslations();
  return (
    <span className={css.label}>
      {leading}
      <span>
        {count === undefined
          ? label
          : t.rich("web.shell.fold.count", {
              count,
              label: () => label,
              number: (chunks) => <span className={css.count}>{chunks}</span>,
            })}
      </span>
    </span>
  );
}

export function TaskFold({
  label,
  leading,
  count,
  children,
  ...state
}: FoldState & {
  label: ReactNode | ((open: boolean) => ReactNode);
  leading?: ReactNode;
  count?: number;
  children?: ReactNode;
}) {
  return (
    <Disclosure className={css.fold} {...state}>
      <DisclosureTrigger variant="row">
        {({ open }) => (
          <TaskFoldLabel
            label={typeof label === "function" ? label(open) : label}
            leading={leading}
            count={count}
          />
        )}
      </DisclosureTrigger>
      <DisclosurePanel>{children}</DisclosurePanel>
    </Disclosure>
  );
}

type FoldInteraction = {
  pointer: boolean;
  height: number;
  opacity?: ReadonlyMap<Element, number>;
  remaining?: number;
};

function displayedOpacity(rows: Iterable<Element>) {
  return new Map(
    Array.from(rows, (row) => [row, Number(getComputedStyle(row).opacity)]),
  );
}

export function ReviewTaskFold({
  defaultOpen,
  more,
  oldestFirst,
  onOpenChange,
  children,
}: {
  defaultOpen?: boolean;
  more: number;
  oldestFirst?: boolean;
  onOpenChange?: (open: boolean) => void;
  children: ReactNode;
}) {
  const t = useTranslations();
  const id = useId();
  const [open, setOpen] = useState(defaultOpen ?? false);
  const clip = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const interaction = useRef<FoldInteraction | null>(null);
  const motion = useRef<{ clip: Animation; cancel: () => void } | null>(null);
  const previewRows = useRef<readonly HTMLElement[]>([]);
  const expanded = open || !more;

  useLayoutEffect(() => {
    const button = trigger.current;
    if (!button) return;
    // The SDK writes its panel id while the trigger controls the whole review list.
    const link = () => {
      if (button.getAttribute("aria-controls") !== id)
        button.setAttribute("aria-controls", id);
    };
    link();
    const observer = new MutationObserver(link);
    observer.observe(button, { attributeFilter: ["aria-controls"] });
    return () => {
      observer.disconnect();
    };
  }, [id, more]);

  useLayoutEffect(() => {
    const area = clip.current;
    const rows = content.current;
    if (!area || !rows) return;
    const children = [...rows.children].filter(
      (child): child is HTMLElement => child instanceof HTMLElement,
    );
    const preview = children.slice(0, 2);
    const extra = children.slice(2);
    const previousPreview = previewRows.current;
    previewRows.current = preview;
    const rolesChanged =
      previousPreview.length !== preview.length ||
      preview.some((row) => !previousPreview.includes(row));
    const active = motion.current;
    const previous =
      interaction.current ??
      (active && rolesChanged
        ? {
            pointer: true,
            height: area.getBoundingClientRect().height,
            opacity: displayedOpacity(children),
            remaining:
              Number(active.clip.effect?.getComputedTiming().endTime ?? 0) -
              Number(active.clip.currentTime ?? 0),
          }
        : null);
    interaction.current = null;
    if (previous) active?.cancel();

    const fullSize = () => rows.getBoundingClientRect().height;
    const previewSize = () =>
      preview.reduce((sum, row) => sum + row.getBoundingClientRect().height, 0);
    const resize = () => {
      area.style.blockSize = expanded ? "auto" : `${String(previewSize())}px`;
    };
    resize();
    for (const row of extra) row.inert = !expanded;
    for (const row of preview) row.inert = false;
    const observer = new ResizeObserver(resize);
    for (const row of preview) observer.observe(row);

    if (previous?.pointer && !motionReduced()) {
      const style = getComputedStyle(area);
      const duration =
        previous.remaining ?? motionDuration(style, "--disclosure-motion-size");
      const easing = style.getPropertyValue("--easing-out").trim();
      const height = expanded ? fullSize() : previewSize();
      const fades = children.flatMap((row, index) => {
        const continuation = index >= preview.length;
        const from =
          previous.opacity?.get(row) ?? Number(!continuation || !expanded);
        const to = Number(!continuation || expanded);
        return from === to ? [] : [{ row, from, to }];
      });
      if (
        duration > 0 &&
        (Math.abs(height - previous.height) >= 1 || fades.length)
      ) {
        area.dataset.moving = "";
        const clipMotion = area.animate(
          [
            { blockSize: `${String(previous.height)}px` },
            { blockSize: `${String(height)}px` },
          ],
          { duration, easing },
        );
        const animations = [
          clipMotion,
          ...fades.map(({ row, from, to }) =>
            row.animate([{ opacity: from }, { opacity: to }], {
              duration,
              easing,
            }),
          ),
        ];
        const cancel = () => {
          if (motion.current?.cancel !== cancel) return;
          motion.current = null;
          stopWatching();
          for (const animation of animations) animation.cancel();
          delete area.dataset.moving;
        };
        const stopWatching = observeMotionReduction(cancel);
        motion.current = { clip: clipMotion, cancel };
        void Promise.allSettled(
          animations.map((animation) => animation.finished),
        ).then(cancel);
      }
    } else if (previous && !previous.pointer && expanded) {
      requestAnimationFrame(() => {
        extra[0]
          ?.querySelector<HTMLElement>("button:not(:disabled), a[href]")
          ?.focus();
      });
    }
    return () => {
      observer.disconnect();
    };
  });

  useLayoutEffect(
    () => () => {
      motion.current?.cancel();
    },
    [],
  );

  function handleOpenChange(next: boolean) {
    setOpen(next);
    onOpenChange?.(next);
  }

  return (
    <Disclosure
      className={css.fold}
      open={open}
      onOpenChange={handleOpenChange}
    >
      <div
        className={css.reviewClip}
        data-collapsed={!expanded || undefined}
        id={id}
        ref={clip}
      >
        <div ref={content}>{children}</div>
      </div>
      {more > 0 && (
        <DisclosureTrigger
          aria-controls={id}
          ref={trigger}
          variant="row"
          onClickCapture={(event) => {
            const area = clip.current;
            if (!area) return;
            const pointer = event.detail > 0;
            const opacity =
              pointer && motion.current && content.current
                ? displayedOpacity(content.current.children)
                : undefined;
            interaction.current = {
              pointer,
              height: area.getBoundingClientRect().height,
              opacity,
            };
          }}
        >
          {open
            ? t("web.tasks.fold.fewer")
            : oldestFirst
              ? t("web.tasks.fold.oldest", { count: more })
              : t("web.tasks.fold.more", { count: more })}
        </DisclosureTrigger>
      )}
    </Disclosure>
  );
}
