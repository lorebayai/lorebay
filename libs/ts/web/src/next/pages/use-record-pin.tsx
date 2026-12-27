"use client";

import { useTranslations } from "#translator";
import type { RecordPinControls } from "@lorebay/ui/pin-button";
import {
  createToaster,
  LongToastDuration,
  ToastRegion,
} from "@lorebay/ui/toast";
import { useRouter } from "next/navigation";
import {
  useContext,
  useEffectEvent,
  useLayoutEffect,
  useOptimistic,
  useRef,
  useState,
  useTransition,
} from "react";

import type { WritesClosed } from "../../api/space-settings";
import type { RecordPinState } from "../../server/record-pin-read";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { refreshPage } from "../../shell/navigation";
import { usePinUndoFeedback } from "../../shell/pin-undo";
import { pinAction, unpinAction } from "../actions/space-layout";
import { networkResult } from "./network-result";

export type RecordPinSpace = {
  name?: string | null;
  role?: "owner" | "admin" | "contributor" | "viewer" | null;
  closed?: WritesClosed;
};

export type RecordPinTarget = {
  id: string;
  objectName: string;
  kind?: "live-view";
  version?: number;
};

export function useRecordPin({
  namespaceId,
  spaceId,
  space,
  record,
  pin,
}: {
  namespaceId: string;
  spaceId: string;
  space: RecordPinSpace;
  record: RecordPinTarget | undefined;
  pin: RecordPinState | undefined;
}) {
  const t = useTranslations();
  const router = useRouter();
  const serverPin = record && pin?.recordId === record.id ? pin : undefined;
  const [optimisticPin, setOptimisticPin] = useOptimistic(serverPin);
  const [, startPin] = useTransition();
  const pinFeedback = usePinUndoFeedback();
  const longToastDuration = useContext(LongToastDuration);
  const [pinErrorToaster] = useState(() =>
    createToaster({ duration: longToastDuration }),
  );
  const activePin =
    record && optimisticPin?.recordId === record.id ? optimisticPin : undefined;
  const canPin =
    (space.role === "owner" || space.role === "admin") && !space.closed;
  const writableRecord = useRef<string>(undefined);
  const undoKey = record && `${record.kind ?? "record"}:${record.id}`;
  const dismissUndo = useEffectEvent((key: string) =>
    pinFeedback?.dismiss(key),
  );
  useLayoutEffect(() => {
    if (!undoKey) return;
    if (!canPin) {
      dismissUndo(undoKey);
      return;
    }
    writableRecord.current = undoKey;
    return () => {
      writableRecord.current = undefined;
      dismissUndo(undoKey);
    };
  }, [canPin, undoKey]);
  const displayedPin: RecordPinState | undefined = activePin
    ? activePin.pinned && activePin.version === record?.version
      ? activePin
      : { recordId: activePin.recordId, pinned: false }
    : undefined;

  const changePin = (
    target: RecordPinTarget,
    next: boolean,
    intent?: "undo",
    restore?: { place?: number; version?: number; by?: string },
  ) => {
    const key = `${target.kind ?? "record"}:${target.id}`;
    if (writableRecord.current !== key) return;
    const place =
      next && intent === "undo"
        ? restore?.place
        : !next && activePin?.pinned && activePin.recordId === target.id
          ? activePin.place
          : undefined;
    const version =
      next && intent === "undo" ? restore?.version : target.version;
    const previousVersion =
      activePin?.pinned && activePin.recordId === target.id
        ? activePin.version
        : undefined;
    const previousPlace =
      activePin?.pinned && activePin.recordId === target.id
        ? activePin.place
        : undefined;
    const spaceName = space.name ?? "";
    const pinnedText = (translate: typeof t) =>
      translate("web.shell.recordPin.pinned", {
        name: target.objectName,
        space: spaceName,
      });
    const unpinnedText = (translate: typeof t) =>
      translate("web.shell.recordPin.unpinned", {
        name: target.objectName,
        space: spaceName,
      });
    startPin(async () => {
      setOptimisticPin(
        next
          ? {
              recordId: target.id,
              pinned: true,
              place: place ?? previousPlace,
              version,
              by: intent === "undo" ? restore?.by : undefined,
              pinnedBy: undefined,
            }
          : { recordId: target.id, pinned: false },
      );
      const idempotencyKey = newIdempotencyKey();
      const result = await networkResult(() =>
        next
          ? pinAction({
              namespace: namespaceId,
              space: spaceId,
              record: target.id,
              kind: target.kind,
              version,
              place: intent === "undo" ? place : undefined,
              idempotencyKey,
              moveKey:
                intent === "undo" && place !== undefined
                  ? newIdempotencyKey()
                  : undefined,
            })
          : unpinAction({
              namespace: namespaceId,
              space: spaceId,
              record: target.id,
              idempotencyKey,
            }),
      );
      if (!result.ok) {
        pinErrorToaster(
          refusalText(t, result) ?? t("web.shell.recordPin.updateFailed"),
        );
        return;
      }
      if (next && result.value) {
        pinErrorToaster(result.value);
      }
      if (next) {
        pinFeedback?.pinned(key, pinnedText);
      } else if (writableRecord.current === key) {
        const undoBy =
          activePin?.pinned && activePin.recordId === target.id
            ? activePin.by
            : undefined;
        pinFeedback?.unpinned({
          key,
          message: unpinnedText,
          restoredMessage: pinnedText,
          restore: () => {
            changePin(target, true, "undo", {
              place: previousPlace,
              version: previousVersion,
              by: undoBy,
            });
            return false;
          },
        });
      }
      refreshPage(() => {
        router.refresh();
      });
    });
  };

  const controls: RecordPinControls | undefined =
    record && displayedPin && (canPin || displayedPin.pinned)
      ? {
          objectName: record.objectName,
          targets: [
            {
              id: spaceId,
              label: space.name ?? "",
              pinned: displayedPin.pinned,
              disabled: !canPin,
              pinnedBy: displayedPin.pinned ? displayedPin.pinnedBy : undefined,
            },
          ],
          onTargetChange: canPin
            ? (_id, next, intent) => {
                changePin(record, next, intent);
              }
            : undefined,
        }
      : undefined;

  return {
    controls,
    pin: activePin,
    toaster: <ToastRegion toaster={pinErrorToaster} maxVisible={1} />,
  };
}
