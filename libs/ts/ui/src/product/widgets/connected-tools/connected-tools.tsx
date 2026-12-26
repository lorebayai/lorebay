"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { Plug } from "lucide-react";
import { useCallback, useId, useLayoutEffect, useRef, useState } from "react";
import { CountStrip, type CountStripItem } from "../../../patterns/count-strip";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import type { WidgetGridProps } from "../../../patterns/widget-grid";
import { createToaster, ToastRegion } from "../../../primitives/toast";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import {
  disconnectFeedback,
  renderConnectedToolsToast,
} from "./connected-tools-feedback";
import {
  isDisconnectable,
  orderValues,
  sameStatus,
  sortSignIns,
  type ConnectedToolRecord,
  type ConnectedToolResult,
  type ConnectedToolStatus,
  type ConnectedToolsOrder,
} from "./connected-tools-model";
import { SignIn } from "./connected-tools-row";
import styles from "./connected-tools.module.css";

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type ConnectedToolsProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "seeAll" | "loadingPlaceholder"
> & {
  records: readonly ConnectedToolRecord[];
  /** Limits the result data independently of WidgetFrame's scope controls. */
  scopeIds?: readonly string[];
  viewer?: boolean;
  order?: ConnectedToolsOrder;
  defaultOrder?: ConnectedToolsOrder;
  onOrderChange?: (order: ConnectedToolsOrder) => void;
  seeAll?: Destination;
  /** Return the updated sign-in after its connect step completes. */
  onReconnect?: (
    record: ConnectedToolRecord,
    signal: AbortSignal,
  ) => Promise<ConnectedToolResult>;
  /** Persists a disconnection once its Undo is dismissed without being used. */
  onDisconnect?: (
    record: ConnectedToolRecord,
    signal: AbortSignal,
  ) => void | Promise<void>;
  feedback?: Pick<NonNullable<WidgetGridProps["feedback"]>, "toaster">;
};

const ready = { kind: "ready" } as const;
const undoDuration = 10_000;
const limits = { S: 3, M: 5, L: 8, phone: 1 };
const countItemDefs = [
  {
    id: "needs-sign-in",
    labelKey: "ui.agents.connectedTools.countNeedsSignIn",
    tone: "warning",
    loud: true,
  },
  {
    id: "waiting-ok",
    labelKey: "ui.agents.connectedTools.countWaitingOk",
    tone: "info",
  },
  {
    id: "unused",
    labelKey: "ui.agents.connectedTools.countUnused",
    tone: "neutral",
  },
  {
    id: "live",
    labelKey: "ui.agents.connectedTools.countLive",
    tone: "success",
  },
] as const;

type Action = "reconnect" | "disconnect";
type Change = {
  source: ConnectedToolRecord;
  sortStatus: ConnectedToolStatus;
  previous?: ConnectedToolResult;
  action: Action;
  controller: AbortController;
} & (
  | { phase: "pending" }
  | {
      phase: "undo";
      result: ConnectedToolResult;
      send: () => Promise<void>;
      toast: { id: string; timer: number; dismiss: () => void };
    }
  | {
      phase: "saving" | "done";
      result: ConnectedToolResult;
      acknowledged?: boolean;
    }
  | { phase: "failed"; error: string }
);

function effectiveResult(source: ConnectedToolRecord, change?: Change) {
  if (change?.phase === "undo" || change?.phase === "saving")
    return change.result;
  if (!change || !sameStatus(source.status, change.source.status)) return;
  return change.phase === "done" ? change.result : change.previous;
}

function undoDeadline() {
  return performance.now() + undoDuration;
}

function Summary({
  records,
  phone,
}: {
  records: readonly ConnectedToolRecord[];
  phone: boolean;
}) {
  const t = useTranslations();
  const connected = records.filter(
    ({ status }) => status.state !== "disconnected",
  );
  const agents = new Set(connected.map(({ agent }) => agent.id)).size;
  const off = records.length - connected.length;
  const items: CountStripItem[] = countItemDefs.map(
    ({ labelKey, ...item }) => ({
      ...item,
      label: t(labelKey),
      count: records.filter(({ status }) => status.state === item.id).length,
    }),
  );

  return (
    <div className={styles.summary}>
      <p className={styles.lead} dir="auto">
        {t.rich("ui.agents.connectedTools.summaryLead", {
          tools: connected.length,
          agents,
          muted: (chunks) => <span>{chunks}</span>,
        })}
      </p>
      <CountStrip
        className={styles.counts}
        name={t("ui.agents.connectedTools.countStripName")}
        items={items}
        variant={phone ? "words" : "thin"}
        by="state"
      />
      {off > 0 && (
        <p className={styles.off}>
          {t("ui.agents.connectedTools.disconnectedCount", { count: off })}
        </p>
      )}
    </div>
  );
}

function emptyIllustration() {
  return (
    <span className={styles.empty} aria-hidden="true">
      <span />
      <span />
      <span />
    </span>
  );
}

export function ConnectedTools({
  records,
  scopeIds,
  viewer,
  size = "M",
  order,
  defaultOrder = "state",
  onOrderChange,
  seeAll,
  onReconnect,
  onDisconnect,
  feedback,
  state = ready,
  menu,
  className,
  cardClassName,
  ref,
  ...frame
}: ConnectedToolsProps) {
  const t = useTranslations();
  const orderOptions = [
    {
      value: "state" as const,
      label: t("ui.agents.connectedTools.orderState"),
    },
    {
      value: "agent" as const,
      label: t("ui.agents.connectedTools.orderAgent"),
    },
    {
      value: "tool" as const,
      label: t("ui.agents.connectedTools.orderTool"),
    },
  ];
  const id = useId();
  const [localOrder, setOrder] = useState(defaultOrder);
  const [localToaster] = useState(() => createToaster());
  const [changes, setChanges] = useState<ReadonlyMap<string, Change>>(
    new Map(),
  );
  const [announcement, announce] = useState("");
  const active = useRef(new Map<string, Change>());
  const root = useRef<HTMLElement>(null);
  const attachFrame = useCallback(
    (element: HTMLElement | null) => {
      root.current = element;
      if (typeof ref === "function") {
        const cleanup = ref(element);
        if (typeof cleanup === "function")
          return () => {
            root.current = null;
            cleanup();
          };
      } else if (ref) ref.current = element;
    },
    [ref],
  );
  const focusedRow = useRef<string | undefined>(undefined);
  const restoreFocus = useRef<{ id: string; action: Action } | undefined>(
    undefined,
  );
  const toaster = feedback?.toaster ?? localToaster;
  const menuOrder = orderValues.find((value) => value === menu?.order?.value);
  const resolvedOrder = menuOrder ?? order ?? localOrder;
  const readyBody = state.kind === "ready" || state.kind === "stale";
  const compact = size === "S" || size === "phone";
  const scoped = records.filter(
    ({ spaceIds }) =>
      !scopeIds?.length || scopeIds.some((scope) => spaceIds.includes(scope)),
  );

  function setChange(id: string, next?: Change) {
    if (next) active.current.set(id, next);
    else active.current.delete(id);
    setChanges(new Map(active.current));
  }

  function allowed(record: ConnectedToolRecord, action: Action) {
    return (
      !viewer &&
      readyBody &&
      (action === "reconnect"
        ? onReconnect != null && record.permissions?.reconnect !== false
        : onDisconnect != null && record.permissions?.disconnect !== false)
    );
  }

  function rowElement(recordId: string) {
    return root.current?.ownerDocument.getElementById(`${id}-${recordId}`);
  }

  function moveFocusToRow(recordId: string) {
    const row = rowElement(recordId);
    if (row?.contains(row.ownerDocument.activeElement)) {
      row.focus({ preventScroll: true });
    }
  }

  function focusRowOrHeading(recordId: string) {
    const heading = root.current?.querySelector<HTMLElement>(
      ":scope > header :is(h2, h3, h4, h5, h6)",
    );
    (rowElement(recordId) ?? heading)?.focus({ preventScroll: true });
  }

  function feedbackHasFocus(toastId: string) {
    return (
      root.current?.ownerDocument.activeElement
        ?.closest("[data-connected-tools-feedback]")
        ?.getAttribute("data-connected-tools-feedback") === toastId
    );
  }

  useLayoutEffect(() => {
    const document = root.current?.ownerDocument;
    if (!document) return;
    function forgetOutsideFocus(event: Event) {
      if (
        event.target instanceof Node &&
        !root.current?.contains(event.target)
      ) {
        focusedRow.current = undefined;
      }
    }
    document.addEventListener("focusin", forgetOutsideFocus, true);
    document.addEventListener("pointerdown", forgetOutsideFocus, true);
    return () => {
      document.removeEventListener("focusin", forgetOutsideFocus, true);
      document.removeEventListener("pointerdown", forgetOutsideFocus, true);
    };
  }, []);

  useLayoutEffect(() => {
    if (!readyBody) return;
    for (const [recordId, change] of active.current) {
      const record = records.find((row) => row.id === recordId);
      if (
        record &&
        change.phase === "done" &&
        record.agent.id === change.source.agent.id
      ) {
        const acknowledges = record.status.state === change.result.status.state;
        if (acknowledges && !change.acknowledged)
          setChange(recordId, { ...change, acknowledged: true });
        if (acknowledges) continue;
        // Once the server has shown the result, any later status is a new transition.
        if (change.acknowledged) {
          setChange(recordId, undefined);
          continue;
        }
      }
      const unchanged =
        record &&
        record.agent.id === change.source.agent.id &&
        (sameStatus(record.status, change.source.status) ||
          record.status.state === change.previous?.status.state ||
          ((change.phase === "saving" || change.phase === "done") &&
            record.status.state === change.result.status.state));
      if (
        unchanged &&
        (change.phase === "done" || allowed(record, change.action))
      )
        continue;
      const rollback = unchanged && change.previous;
      setChange(
        recordId,
        rollback
          ? {
              source: change.source,
              sortStatus: change.sortStatus,
              action: change.action,
              controller: change.controller,
              phase: "done",
              result: rollback,
            }
          : undefined,
      );
      change.controller.abort();
      if (change.phase === "undo") {
        if (feedbackHasFocus(change.toast.id)) focusRowOrHeading(recordId);
        window.clearTimeout(change.toast.timer);
        change.toast.dismiss();
      }
    }
  });

  useLayoutEffect(() => {
    const document = root.current?.ownerDocument;
    if (!document) return;
    const currentFocus = document.activeElement;
    const shouldRestore = restoreFocus.current;
    restoreFocus.current = undefined;
    if (
      shouldRestore &&
      ((currentFocus === document.body &&
        focusedRow.current === shouldRestore.id) ||
        rowElement(shouldRestore.id)?.contains(currentFocus))
    ) {
      const row = rowElement(shouldRestore.id);
      const action = row?.querySelector<HTMLElement>(
        `[data-connection-action="${shouldRestore.action}"]`,
      );
      (action ?? row)?.focus({ preventScroll: true });
    }
    if (document.activeElement === document.body && focusedRow.current) {
      focusRowOrHeading(focusedRow.current);
    } else if (currentFocus && !root.current?.contains(currentFocus)) {
      focusedRow.current = undefined;
    }
  });

  useLayoutEffect(() => {
    const operations = active.current;
    return () => {
      const outstanding = Array.from(operations.values());
      operations.clear();
      for (const change of outstanding) {
        if (change.phase === "undo") {
          window.clearTimeout(change.toast.timer);
          change.toast.dismiss();
          // A dismissed widget has no surface for reporting a failed write.
          void change.send().catch(() => undefined);
        }
      }
    };
  }, []);

  async function reconnect(
    source: ConnectedToolRecord,
    record: ConnectedToolRecord,
  ) {
    if (
      !onReconnect ||
      compact ||
      !allowed(source, "reconnect") ||
      record.status.state !== "needs-sign-in"
    )
      return;
    const prior = active.current.get(record.id);
    if (prior && prior.phase !== "failed" && prior.phase !== "done") return;
    const controller = new AbortController();
    const pending = {
      source,
      sortStatus: prior?.sortStatus ?? source.status,
      previous: effectiveResult(source, prior),
      action: "reconnect",
      phase: "pending",
      controller,
    } as const;
    const who = t("ui.agents.connectedTools.who", {
      agent: `\u2068${record.agent.name}\u2069`,
      tool: `\u2068${record.name}\u2069`,
    });
    moveFocusToRow(record.id);
    setChange(record.id, pending);
    announce(t("ui.agents.connectedTools.reconnectingAnnounce", { who }));
    try {
      const result = await onReconnect(record, controller.signal);
      if (active.current.get(record.id) !== pending) return;
      setChange(record.id, { ...pending, phase: "done", result });
      if (result.status.state === "live")
        announce(t("ui.agents.connectedTools.reconnectedAnnounce", { who }));
      else announce(t("ui.agents.connectedTools.updatedAnnounce", { who }));
    } catch {
      if (active.current.get(record.id) !== pending) return;
      restoreFocus.current = { id: record.id, action: "reconnect" };
      setChange(record.id, {
        ...pending,
        phase: "failed",
        error: t("ui.agents.connectedTools.reconnectFailed"),
      });
      announce("");
    }
  }

  function disconnect(
    source: ConnectedToolRecord,
    record: ConnectedToolRecord,
    keyboard: boolean,
  ) {
    if (
      !onDisconnect ||
      compact ||
      !allowed(source, "disconnect") ||
      !isDisconnectable(record.status.state)
    )
      return;
    const prior = active.current.get(record.id);
    if (prior && prior.phase !== "failed" && prior.phase !== "done") return;

    moveFocusToRow(record.id);
    toaster.dismiss();

    const controller = new AbortController();
    const before = {
      source,
      sortStatus: prior?.sortStatus ?? source.status,
      previous: effectiveResult(source, prior),
      action: "disconnect",
      controller,
    } as const;
    const who = t("ui.agents.connectedTools.who", {
      agent: `\u2068${record.agent.name}\u2069`,
      tool: `\u2068${record.name}\u2069`,
    });
    const deadline = undoDeadline();
    const disconnected: ConnectedToolResult = {
      status: {
        state: "disconnected",
        label: t("ui.agents.connectedTools.disconnectedNowByYou"),
      },
      firstUsed: record.firstUsed,
      lastUsed: record.lastUsed,
    };

    async function send() {
      await onDisconnect?.(record, controller.signal);
    }

    async function persist() {
      if (active.current.get(record.id) !== undo) return;
      const saving = {
        ...before,
        result: disconnected,
        phase: "saving",
      } as const;
      setChange(record.id, saving);
      try {
        await send();
        if (active.current.get(record.id) === saving) {
          setChange(record.id, { ...saving, phase: "done" });
        }
      } catch {
        if (active.current.get(record.id) !== saving) return;
        restoreFocus.current = { id: record.id, action: "disconnect" };
        setChange(record.id, {
          ...before,
          phase: "failed",
          error: t("ui.agents.connectedTools.disconnectFailed"),
        });
      }
    }

    const toastId = toaster(
      t("ui.agents.connectedTools.disconnectedToast", { who }),
      {
        // Undo runs on its own timer, which keeps going while the toast has focus.
        duration: Infinity,
        data: {
          kind: disconnectFeedback,
          focus: keyboard
            ? (element: HTMLButtonElement | null) => {
                if (
                  element &&
                  rowElement(record.id) === element.ownerDocument.activeElement
                ) {
                  element.focus({ preventScroll: true });
                }
              }
            : undefined,
        },
        dismissible: false,
        action: {
          label: t("ui.agents.connectedTools.undo"),
          onAction: () => {
            if (active.current.get(record.id) !== undo) return;
            if (performance.now() >= deadline) {
              void persist();
              return;
            }
            if (feedbackHasFocus(toastId)) focusRowOrHeading(record.id);
            if (
              rowElement(record.id) ===
              root.current?.ownerDocument.activeElement
            ) {
              restoreFocus.current = { id: record.id, action: "disconnect" };
            }
            setChange(record.id, prior);
            announce(t("ui.agents.connectedTools.restoredAnnounce", { who }));
          },
        },
        onDismiss: ({ reason }) => {
          window.clearTimeout(undo.toast.timer);
          if (feedbackHasFocus(toastId)) focusRowOrHeading(record.id);
          if (reason !== "action") void persist();
        },
      },
    );
    const undo = {
      ...before,
      phase: "undo",
      result: disconnected,
      send,
      toast: {
        id: toastId,
        dismiss: () => {
          toaster.dismiss(toastId);
        },
        timer: window.setTimeout(() => {
          toaster.dismiss(toastId);
        }, undoDuration),
      },
    } as const;
    setChange(record.id, undo);
  }

  const rows = scoped.map((source) => {
    const change = changes.get(source.id);
    const result = effectiveResult(source, change);
    const record = result
      ? { ...source, ...result, note: result.note }
      : source;
    const sortKey = change ? { ...source, status: change.sortStatus } : source;
    return { source, record, change, sortKey };
  });
  const format = useFormats();
  const sorted = rows
    .filter(({ sortKey }) => size === "L" || sortKey.status.state !== "live")
    .sort((a, b) =>
      sortSignIns(a.sortKey, b.sortKey, resolvedOrder, format.compare),
    )
    .slice(0, limits[size]);
  const empty =
    state.kind === "empty" || (state.kind === "ready" && !scoped.length);
  const emptyMessage = t("ui.agents.connectedTools.empty");
  const emptyState = {
    kind: "empty",
    message: emptyMessage,
    illustration: emptyIllustration(),
  } as const;
  const body = !scoped.length ? (
    <div className={styles.staleEmpty}>
      {emptyIllustration()} {emptyMessage}
    </div>
  ) : (
    <div className={styles.content}>
      <Summary
        records={rows.map(({ record }) => record)}
        phone={size === "phone"}
      />
      <ul
        className={styles.rows}
        aria-label={t("ui.agents.connectedTools.rowsLabel")}
        hidden={!sorted.length}
      >
        {sorted.map(({ source, record, change }) => {
          const pending = change?.phase === "pending";
          const canReconnect =
            !compact &&
            allowed(source, "reconnect") &&
            record.status.state === "needs-sign-in";
          const canDisconnect =
            !compact &&
            allowed(source, "disconnect") &&
            isDisconnectable(record.status.state);
          return (
            <SignIn
              key={record.id}
              id={`${id}-${record.id}`}
              record={record}
              compact={compact}
              full={size === "L"}
              pending={pending && canReconnect}
              error={
                change?.phase === "failed" && allowed(source, change.action)
                  ? change.error
                  : undefined
              }
              onFocusRow={() => {
                focusedRow.current = record.id;
              }}
              onReconnect={
                canReconnect ? () => void reconnect(source, record) : undefined
              }
              onDisconnect={
                canDisconnect
                  ? (keyboard) => {
                      disconnect(source, record, keyboard);
                    }
                  : undefined
              }
            />
          );
        })}
      </ul>
    </div>
  );

  return (
    <>
      <WidgetFrame
        {...frame}
        ref={attachFrame}
        title={t("ui.agents.connectedTools.title")}
        icon={Plug}
        size={size}
        state={
          empty
            ? { ...emptyState, ...(state.kind === "empty" ? state : {}) }
            : state.kind === "loading"
              ? { ...state, shape: "rows" }
              : state
        }
        className={cx(styles.frame, className)}
        cardClassName={cx(styles.card, cardClassName)}
        menu={{
          ...menu,
          order: menu?.order ?? {
            value: resolvedOrder,
            options: orderOptions,
            onChange: (value) => {
              const next = orderOptions.find(
                (option) => option.value === value,
              )?.value;
              if (next == null) return;
              setOrder(next);
              onOrderChange?.(next);
            },
          },
        }}
        seeAll={
          seeAll && { ...seeAll, label: t("ui.agents.connectedTools.seeAll") }
        }
      >
        {readyBody ? body : null}
      </WidgetFrame>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      {!feedback && (
        <ToastRegion
          align="center"
          toaster={toaster}
          maxVisible={1}
          children={renderConnectedToolsToast}
        />
      )}
    </>
  );
}
