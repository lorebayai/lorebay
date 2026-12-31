"use client";

import type { Translate } from "../../../../messages";
import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ChevronRight, ChevronUp, X } from "lucide-react";
import {
  useLayoutEffect,
  useId,
  useRef,
  useState,
  useSyncExternalStore,
  type Ref,
} from "react";
import { flushSync } from "react-dom";
import { useFormats, type Formats } from "../../../format";
import { Icon } from "../../../icon";
import { PhoneSheet, PhoneSheetContent } from "../../../patterns/phone-sheet";
import { DrawerClose } from "../../../primitives/drawer";
import { IconButton } from "../../../primitives/icon-button";
import { Link } from "../../../primitives/link";
import { nativeFocusOriginProps } from "../../../styles/focus-origin";
import { partClassName } from "../../../styles/part-class-name";
import { FileThumbnail } from "../file-thumbnail";
import { FileTile, type FileTileProps } from "../file-tile";
import { animateFiles, animateNeighbors, motionAllowed } from "./stack-motion";
import styles from "./file-stack-card.module.css";

type StackDetails = {
  name: string;
  files: readonly FileTileProps[];
  /** Plural label following the file count, such as “PDFs” or “files”. */
  fileType: string;
  age?: string;
  author?: string;
  /** Pair with allFilesHref to cap the number of files rendered when open. */
  previewLimit?: number;
  allFilesHref?: string;
};

export type FileStackCardProps = Omit<PartProps<"div">, "children"> &
  StackDetails & {
    presentation?: "auto" | "inline" | "sheet";
  };

const phoneQuery = "(width <= 520px)";

function subscribeToPhone(update: () => void) {
  const media = window.matchMedia(phoneQuery);
  media.addEventListener("change", update);
  return () => {
    media.removeEventListener("change", update);
  };
}

function phoneViewport() {
  return window.matchMedia(phoneQuery).matches;
}

function serverViewport() {
  return false;
}

function describe(
  stack: StackDetails,
  t: Translate,
  format: Formats,
  expanded = false,
) {
  const count =
    stack.fileType === "files"
      ? t("ui.files.fileStackCard.fileCount", { count: stack.files.length })
      : t("ui.files.fileStackCard.typedCount", {
          count: format.number(stack.files.length),
          fileType: stack.fileType,
        });
  return [count, expanded && stack.author, stack.age]
    .filter(Boolean)
    .join(" · ");
}

function StackPile({ files }: { files: readonly FileTileProps[] }) {
  const format = useFormats();
  const [top, second, third] = files;
  if (!top) return null;

  return (
    <span className={styles.pile} aria-hidden="true">
      {third && (
        <span className={styles.back}>
          <FileThumbnail
            className={styles.preview}
            preview={third.preview}
            draft={third.draft}
          />
        </span>
      )}
      {second && (
        <span className={styles.middle}>
          <FileThumbnail
            className={styles.preview}
            preview={second.preview}
            draft={second.draft}
          />
        </span>
      )}
      <FileThumbnail
        className={styles.preview}
        preview={top.preview}
        draft={top.draft}
      />
      {second && (
        <span className={styles.count}>+{format.number(files.length - 1)}</span>
      )}
    </span>
  );
}

function StackCaption({ stack }: { stack: StackDetails }) {
  const t = useTranslations();
  const format = useFormats();
  return (
    <span className={styles.caption}>
      <span className={styles.name} title={stack.name}>
        {stack.name}
      </span>
      <span className={styles.meta}>{describe(stack, t, format)}</span>
    </span>
  );
}

function StackContents({
  stack,
  gridRef,
}: {
  stack: StackDetails;
  gridRef?: Ref<HTMLDivElement>;
}) {
  const t = useTranslations();
  const format = useFormats();
  const { files, allFilesHref, previewLimit } = stack;
  const visible =
    allFilesHref && previewLimit !== undefined
      ? files.slice(0, Math.max(1, previewLimit))
      : files;

  return (
    <>
      <div className={styles.files} ref={gridRef}>
        {visible.map((file) => (
          <FileTile
            {...file}
            key={file.href ?? `${file.name}:${file.version ?? ""}`}
            variant="tile"
          />
        ))}
      </div>
      {allFilesHref && visible.length < files.length && (
        <Link className={styles.all} href={allFilesHref}>
          {t("ui.files.fileStackCard.showAll", {
            count: format.number(files.length),
          })}
          <Icon icon={ChevronRight} />
        </Link>
      )}
    </>
  );
}

type PresentationProps = {
  stack: StackDetails;
  rootProps: Omit<PartProps<"div">, "children">;
  sheet: boolean;
};

function Stack({ stack, rootProps, sheet }: PresentationProps) {
  const t = useTranslations();
  const format = useFormats();
  const [state, setState] = useState<"closed" | "open" | "returning">("closed");
  const open = state === "open" || (!sheet && state === "returning");
  const sheetOpen = sheet && open;
  const id = useId();
  const sheetId = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const close = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const grid = useRef<HTMLDivElement>(null);
  const animations = useRef<Animation[]>([]);
  const returnFocus = useRef(false);
  const closeTimer = useRef<ReturnType<typeof setTimeout> | undefined>(
    undefined,
  );

  useLayoutEffect(
    () => () => {
      clearTimeout(closeTimer.current);
      animations.current.forEach((animation) => {
        animation.cancel();
      });
      animations.current = [];
    },
    [],
  );

  useLayoutEffect(() => {
    if (!sheet) return;
    animations.current.forEach((animation) => {
      animation.cancel();
    });
  }, [sheet]);

  function toggle() {
    const card = trigger.current?.parentElement;
    const pile = trigger.current?.firstElementChild;
    if (!card || !pile || !panel.current) return;

    const opening = state !== "open";
    clearTimeout(closeTimer.current);

    const neighbors = Array.from(card.parentElement?.children ?? []).filter(
      (element) => element !== card,
    );
    const before = neighbors.map((element) => element.getBoundingClientRect());
    const prior = Array.from(grid.current?.children ?? [], (element) => {
      const { opacity, transform } = getComputedStyle(element);
      return { opacity, transform };
    });
    animations.current.forEach((animation) => {
      animation.cancel();
    });
    animations.current = [];

    const motion = motionAllowed(card);
    if (opening) {
      const pileBounds = pile.getBoundingClientRect();
      flushSync(() => {
        setState("open");
      });
      if (motion) {
        animations.current = [
          ...animateNeighbors(neighbors, before),
          ...animateFiles(grid.current, pileBounds, true, prior),
        ];
      }
      close.current?.focus({ preventScroll: true });
      return;
    }

    returnFocus.current = card.contains(document.activeElement);

    function collapse() {
      const restore =
        returnFocus.current && card?.contains(document.activeElement);
      const beforeClose = neighbors.map((element) =>
        element.getBoundingClientRect(),
      );
      flushSync(() => {
        setState("closed");
      });
      if (motion && card?.dataset.variant === "inline") {
        animations.current = animateNeighbors(neighbors, beforeClose);
      }
      if (restore) trigger.current?.focus({ preventScroll: true });
    }

    if (!motion) {
      collapse();
      return;
    }

    flushSync(() => {
      setState("returning");
    });
    card.setAttribute("data-measuring", "");
    const pileBounds = pile.getBoundingClientRect();
    card.removeAttribute("data-measuring");
    const returning = animateFiles(grid.current, pileBounds, false, prior);
    animations.current = returning;

    function finish() {
      if (animations.current !== returning) return;
      clearTimeout(closeTimer.current);
      collapse();
      returning.forEach((animation) => {
        animation.cancel();
      });
    }

    void Promise.allSettled(
      returning.map((animation) => animation.finished),
    ).then(finish);
    // A throttled animation timeline can leave the panel open after dismissal.
    closeTimer.current = setTimeout(finish, 220);
  }

  const children = (
    <>
      <button
        {...nativeFocusOriginProps}
        ref={trigger}
        className={styles.trigger}
        type="button"
        aria-expanded={open}
        aria-haspopup={sheet ? "dialog" : undefined}
        aria-controls={sheet ? (sheetOpen ? sheetId : undefined) : id}
        onClick={
          sheet
            ? () => {
                setState("open");
              }
            : toggle
        }
      >
        <StackPile files={stack.files} />
        <StackCaption stack={stack} />
        {sheet && <Icon icon={ChevronRight} className={styles.chevron} />}
      </button>
      <div
        className={styles.panel}
        role="group"
        aria-label={t("ui.files.fileStackCard.groupLabel", {
          name: `\u2068${stack.name}\u2069`,
          description: describe(stack, t, format),
        })}
        id={id}
        ref={panel}
        hidden={sheet || !open}
        onBlur={(event) => {
          if (!event.currentTarget.contains(event.relatedTarget)) {
            returnFocus.current = false;
          }
        }}
        onKeyDown={(event) => {
          if (
            event.key !== "Escape" ||
            event.nativeEvent.isComposing ||
            event.defaultPrevented
          )
            return;
          event.stopPropagation();
          if (state === "open") toggle();
        }}
      >
        {!sheet && open && (
          <>
            <button
              {...nativeFocusOriginProps}
              className={styles.collapse}
              ref={close}
              type="button"
              aria-expanded="true"
              aria-controls={id}
              onClick={toggle}
            >
              <Icon icon={ChevronUp} />
              <span title={stack.name}>
                <bdi>{stack.name}</bdi>{" "}
                <small>
                  · <bdi>{describe(stack, t, format, true)}</bdi>
                </small>
              </span>
            </button>
            <StackContents stack={stack} gridRef={grid} />
          </>
        )}
      </div>
      <PhoneSheet
        open={sheetOpen}
        onOpenChange={(visible) => {
          if (sheet) setState(visible ? "open" : "closed");
        }}
      >
        <PhoneSheetContent
          id={sheetId}
          className={styles.sheet}
          title={stack.name}
          context={describe(stack, t, format, true)}
          finalFocus={() => (sheet ? trigger.current : close.current)}
        >
          <DrawerClose
            aria-label={t("ui.files.fileStackCard.close")}
            className={styles.sheetClose}
            render={
              <IconButton label={t("ui.files.fileStackCard.close")} icon={X} />
            }
          >
            <Icon icon={X} size="md" />
          </DrawerClose>
          <StackContents stack={stack} />
        </PhoneSheetContent>
      </PhoneSheet>
    </>
  );
  const { className, render, ...props } = rootProps;
  return renderElement(
    "div",
    mergeProps(
      {
        "data-variant": sheet ? "sheet" : "inline",
        "data-open": !sheet && open ? "" : undefined,
        className: partClassName(styles.root, className),
        children,
      },
      props,
    ),
    render,
  );
}

export function FileStackCard({
  name,
  files,
  fileType,
  age,
  author,
  previewLimit,
  allFilesHref,
  presentation = "auto",
  ...rootProps
}: FileStackCardProps) {
  const phone = useSyncExternalStore(
    subscribeToPhone,
    phoneViewport,
    serverViewport,
  );
  const stack = {
    name,
    files,
    fileType,
    age,
    author,
    previewLimit,
    allFilesHref,
  };
  if (!files.length) return null;

  return (
    <Stack
      stack={stack}
      rootProps={rootProps}
      sheet={presentation === "sheet" || (presentation === "auto" && phone)}
    />
  );
}
