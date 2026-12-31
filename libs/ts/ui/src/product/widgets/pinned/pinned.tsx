"use client";

import { useTranslations } from "#translator";
import {
  usePinFeedback,
  type PinMutationResult,
} from "../../shared/pin-button/pin-feedback";
import {
  BookOpen,
  ChevronRight,
  FileText,
  Link,
  Pencil,
  Pin,
  Target,
} from "lucide-react";
import { useContext, useEffect, useRef, useState } from "react";
import { Icon } from "../../../icon";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { Tile, type TileProps } from "../../../primitives/tile";
import { personFirstName, personInitials } from "../../shared/person-initials";
import {
  createToaster,
  LongToastDuration,
  Toast,
  ToastAction,
  ToastClose,
  ToastProgress,
  ToastRegion,
  ToastTitle,
} from "../../../primitives/toast";
import { cx } from "../../../styles/cx";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "../../files/file-thumbnail";
import { CheckPips, type CheckPipItem } from "../../goals/check-pips";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import styles from "./pinned.module.css";

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type PinnedActor =
  | { kind: "person"; name: string; initial?: string; imageUrl?: string }
  | { kind: "agent"; name: string; letter?: string; tone?: TileProps["tone"] };

export type PinnedContext =
  | { page: "home" }
  | { page: "space"; spaceId: string; view?: "overview" | "files" };

const isolate = (text: string) => `\u2068${text}\u2069`;

const kinds = {
  goal: Target,
  entry: BookOpen,
  "live-view": Pencil,
  file: FileText,
  link: Link,
};

type PinIdentity = {
  id: string;
  title: string;
  space?: { id: string; name: string };
};

export type UnavailablePin = PinIdentity & {
  kind: keyof typeof kinds;
  access: "unavailable";
};

type OpenPin = PinIdentity & { access: "open"; href: string } & (
    | {
        kind: "goal";
        state: StatusState<"goal">;
        checks: readonly CheckPipItem[];
      }
    | {
        kind: "entry";
        summary?: {
          state: StatusState<"knowledge">;
          by: PinnedActor;
          updated: string;
        };
      }
    | {
        kind: "live-view";
        state: StatusState<"task">;
        by: PinnedActor;
        summary: string;
      }
    | {
        kind: "file";
        preview: FileThumbnailPreview;
        version?: { label: string; newer?: Destination & { label: string } };
      }
    | { kind: "link"; source: string }
  );

export type PinnedRecord = OpenPin | UnavailablePin;

export type PinnedProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  context: PinnedContext;
  /** Supply the selected context's records in pin order. Home records belong to the reader. */
  pins: readonly PinnedRecord[];
  /** Saved Space IDs for results, independent of the frame's scope controls. */
  scopeIds?: readonly string[];
  seeAll?: Destination;
  /** Show every pin in the pins panel, using the selected tile form. */
  showAll?: boolean;
  /** Remove a pin and return its restoration callback, or refuse the removal. */
  onUnpin?: (pin: UnavailablePin) => false | (() => PinMutationResult);
};

const limits = { S: 3, M: 3, L: 3, phone: 3 };

function Actor({ actor }: { actor: PinnedActor }) {
  const first = personFirstName(actor.name);
  const initial = personInitials(first, 1);
  return (
    <>
      {actor.kind === "person" ? (
        <Avatar size="xs" className={styles.actor} aria-hidden="true">
          {actor.imageUrl && <AvatarImage src={actor.imageUrl} alt="" />}
          <AvatarFallback>
            {(actor.initial ?? personInitials(actor.name, 1)).toUpperCase()}
          </AvatarFallback>
        </Avatar>
      ) : (
        <Tile
          size="xs"
          className={styles.actor}
          letter={actor.letter ?? initial}
          tone={actor.tone}
        />
      )}{" "}
      {actor.kind === "person" ? first : actor.name}
    </>
  );
}

function PinFace({ pin }: { pin: OpenPin }) {
  switch (pin.kind) {
    case "goal":
      return (
        <div className={styles.face}>
          <StatusLabel object="goal" state={pin.state} />
          <CheckPips
            className={styles.checks}
            name={pin.title}
            checks={pin.checks}
          />
        </div>
      );
    case "entry":
      return (
        <div className={styles.face}>
          {pin.summary ? (
            <>
              <StatusLabel object="knowledge" state={pin.summary.state} />
              <span className={styles.summary}>
                <Actor actor={pin.summary.by} /> · {pin.summary.updated}
              </span>
            </>
          ) : (
            <Icon icon={BookOpen} className={styles.faceIcon} />
          )}
        </div>
      );
    case "live-view":
      return (
        <div className={styles.face}>
          <StatusLabel object="task" state={pin.state} />
          <span className={styles.summary}>
            <Actor actor={pin.by} />
            <br />
            {pin.summary}
          </span>
        </div>
      );
    case "file":
      return (
        <div className={cx(styles.face, styles.fileFace)}>
          <FileThumbnail preview={pin.preview} className={styles.preview} />
        </div>
      );
    case "link":
      return (
        <div className={styles.face}>
          <Icon icon={Link} className={styles.faceIcon} />
          <span className={styles.summary}>{pin.source}</span>
        </div>
      );
  }
}

function PinTile({
  pin,
  context,
  detailed,
  phoneFiles,
  onLink,
}: {
  pin: OpenPin;
  context: PinnedContext;
  detailed: boolean;
  phoneFiles: boolean;
  onLink: (link: HTMLAnchorElement | null) => void;
}) {
  const t = useTranslations();
  const icon = kinds[pin.kind];
  const kindLabels = {
    goal: t("ui.widgets.kinds.goal"),
    entry: t("ui.widgets.kinds.entry"),
    "live-view": t("ui.widgets.kinds.liveView"),
    file: t("ui.widgets.kinds.file"),
    link: t("ui.widgets.kinds.link"),
  } satisfies Record<keyof typeof kinds, string>;
  const label = kindLabels[pin.kind];
  const space =
    pin.space && (context.page === "home" || pin.space.id !== context.spaceId)
      ? pin.space.name
      : undefined;
  const version = pin.kind === "file" ? pin.version : undefined;
  const newer = version?.newer;
  return (
    <li className={styles.tile}>
      {detailed ? (
        <PinFace pin={pin} />
      ) : (
        <span className={styles.glyph}>
          <Icon icon={icon} />
        </span>
      )}
      <a ref={onLink} className={styles.name} href={pin.href}>
        {pin.title}
      </a>
      <span className={styles.meta}>
        {detailed && <Icon icon={icon} className={styles.kindIcon} />}
        <span>
          {label}
          {space && ` · ${space}`}
          {phoneFiles && version && ` · ${version.label}`}
          {phoneFiles &&
            newer &&
            ` · ${t("ui.widgets.versionIsNewer", { version: newer.label })}`}
        </span>
      </span>
      {version && !phoneFiles && (
        <span className={styles.meta}>
          <span>
            {version.label}
            {newer && " ·"}
          </span>
          {newer && (
            <Button
              className={styles.newer}
              variant="ghost"
              size="sm"
              onClick={newer.onClick}
              render={newer.href ? <a href={newer.href} /> : undefined}
            >
              {t("ui.widgets.versionIsNewer", { version: newer.label })}
              <Icon icon={ChevronRight} className={styles.newerIcon} />
            </Button>
          )}
        </span>
      )}
    </li>
  );
}

function PinDraft() {
  return (
    <span className={styles.draft} aria-hidden="true">
      <span />
      <span />
      <span />
    </span>
  );
}

function inContext(pin: PinnedRecord, context: PinnedContext) {
  if (context.page === "home")
    return pin.kind !== "file" && pin.kind !== "link";
  return context.view !== "files" || pin.kind === "file" || pin.kind === "link";
}

export function Pinned({
  context,
  pins,
  scopeIds,
  seeAll,
  showAll = false,
  onUnpin,
  size = "M",
  state,
  cardClassName,
  ...frameProps
}: PinnedProps) {
  const t = useTranslations();
  const feedback = usePinFeedback();
  const longToastDuration = useContext(LongToastDuration);
  const [toaster] = useState(() =>
    createToaster({ duration: longToastDuration }),
  );
  const undoFocusRequested = useRef(false);
  const localRestoreFocus = useRef<string | undefined>(undefined);
  const restoreFocus = feedback?.restoredPin ?? localRestoreFocus;
  const toastRef = useRef<HTMLLIElement>(null);

  useEffect(
    () => () => {
      toaster.dismiss();
    },
    [toaster],
  );

  const visible = pins.filter(
    (pin) =>
      inContext(pin, context) &&
      (!scopeIds?.length || (pin.space && scopeIds.includes(pin.space.id))),
  );
  const home = context.page === "home";
  const shown =
    home && !showAll
      ? visible.slice(0, size === "phone" ? 3 : limits[size])
      : visible;
  const open = shown
    .filter((pin) => pin.access === "open")
    .slice(0, home || showAll ? undefined : limits[size]);
  const unavailable = shown.filter((pin) => pin.access === "unavailable");
  const detailed = size === "M" || size === "L";
  const empty = {
    kind: "empty",
    message:
      context.page === "home"
        ? t("ui.widgets.pinned.emptyHome")
        : t("ui.widgets.pinned.empty"),
    illustration: <PinDraft />,
  } as const;
  const frameState =
    state?.kind === "empty"
      ? { ...empty, ...state }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : (!state || state.kind === "ready") && !visible.length
          ? empty
          : state;

  function focusRestored(id: string, element: HTMLElement | null) {
    if (element && restoreFocus.current === id) {
      requestAnimationFrame(() => {
        if (restoreFocus.current !== id || !element.isConnected) return;
        element.focus({ preventScroll: true });
        if (element.ownerDocument.activeElement === element)
          restoreFocus.current = undefined;
      });
    }
  }

  function remove(pin: UnavailablePin, source: HTMLElement, keyboard: boolean) {
    if (!onUnpin) return;
    const restorePin = onUnpin(pin);
    if (!restorePin) return;
    const undo = restorePin;
    const heading = source
      .closest("[data-size][data-state]")
      ?.querySelector<HTMLElement>("h2, h3, h4, h5, h6");
    if (keyboard) heading?.focus({ preventScroll: true });

    let restored = false;
    function onDismiss(focusInsideToast: boolean) {
      if (
        !restored &&
        heading?.isConnected &&
        (focusInsideToast ||
          (keyboard &&
            source.ownerDocument.activeElement === source.ownerDocument.body))
      )
        heading.focus({ preventScroll: true });
    }
    function restore() {
      restoreFocus.current = pin.id;
      if (undo() === false) {
        restoreFocus.current = undefined;
        return false as const;
      }
      restored = true;
      requestAnimationFrame(() => {
        requestAnimationFrame(() => {
          if (restoreFocus.current === pin.id) restoreFocus.current = undefined;
        });
      });
      feedback?.announce(
        t.rich("ui.widgets.pinned.pinnedName", {
          title: pin.title,
          v: (chunks) => <bdi>{chunks}</bdi>,
        }),
      );
    }
    const unpinnedMessage = t.rich("ui.widgets.pinned.unpinnedName", {
      title: pin.title,
      v: (chunks) => <bdi>{chunks}</bdi>,
    });
    if (feedback) {
      feedback.unpinned(pin.id, unpinnedMessage, restore, {
        keyboard,
        onDismiss,
      });
      return;
    }

    undoFocusRequested.current = keyboard;
    const id = toaster(unpinnedMessage, {
      id: "pinned-unpin",
      onDismiss: () => {
        onDismiss(
          Boolean(
            toastRef.current?.contains(source.ownerDocument.activeElement),
          ),
        );
      },
      action: {
        label: t("ui.widgets.pinned.undo"),
        dismiss: false,
        onAction: () => {
          if (restore() !== false) toaster.dismiss(id);
        },
      },
    });
  }

  return (
    <>
      <WidgetFrame
        {...frameProps}
        title={t("ui.widgets.pinned.title")}
        icon={Pin}
        size={size}
        state={frameState}
        cardClassName={cx(styles.card, cardClassName)}
        seeAll={
          visible.length > 0 && seeAll
            ? { ...seeAll, label: t("ui.widgets.pinned.seeAll") }
            : undefined
        }
      >
        {open.length > 0 && (
          <ul
            className={styles.tiles}
            data-size={size}
            aria-label={t("ui.widgets.pinned.itemsLabel")}
            role="list"
          >
            {open.map((pin) => (
              <PinTile
                key={pin.id}
                pin={pin}
                context={context}
                detailed={detailed}
                phoneFiles={
                  size === "phone" &&
                  context.page === "space" &&
                  context.view === "files"
                }
                onLink={(link) => {
                  focusRestored(pin.id, link);
                }}
              />
            ))}
          </ul>
        )}
        {unavailable.length > 0 && (
          <ul
            className={styles.unavailable}
            aria-label={t("ui.widgets.pinned.unavailableLabel")}
            role="list"
          >
            {unavailable.map((pin) => (
              <li key={pin.id} className={styles.unavailableRow}>
                <StatusLabel object="file" state="cant-open" />
                <span className={styles.unavailableTitle} title={pin.title}>
                  {pin.title}
                </span>
                {onUnpin && (
                  <Button
                    ref={(button) => {
                      focusRestored(pin.id, button);
                    }}
                    type="button"
                    size="sm"
                    aria-label={t("ui.widgets.pinned.unpinName", {
                      title: isolate(pin.title),
                    })}
                    onClick={(event) => {
                      remove(pin, event.currentTarget, event.detail === 0);
                    }}
                  >
                    {t("ui.widgets.pinned.unpin")}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        )}
      </WidgetFrame>
      {onUnpin && !feedback && (
        <ToastRegion toaster={toaster} shortcut={null}>
          {() => (
            <Toast ref={toastRef}>
              <ToastTitle />
              <ToastAction
                ref={(button) => {
                  if (button && undoFocusRequested.current) {
                    undoFocusRequested.current = false;
                    button.focus({ preventScroll: true });
                  }
                }}
              />
              <ToastClose aria-label={t("ui.widgets.pinned.dismiss")} />
              <ToastProgress />
            </Toast>
          )}
        </ToastRegion>
      )}
    </>
  );
}
