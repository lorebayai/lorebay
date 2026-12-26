"use client";

import { PinnedList } from "@lorebay/ui/pin-button";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";

import {
  newIdempotencyKey as newKey,
  refusalText,
  type ActionResult,
} from "../../shell/action-result";
import type { WebMessageKey } from "../../../messages";
import { repinAction, unpinAction } from "../actions/space-layout";
import { networkResult } from "./network-result";
import type { OverviewAnswers } from "./overview-data";

const undoWindow = 10_000;
// Outside the component, where the purity rule doesn't take an event's clock read for a render's.
const undoEnd = () => Date.now() + undoWindow;
const kindKeys = {
  entry: "web.spaces.unpin.kindEntry",
  file: "web.spaces.unpin.kindFile",
  goal: "web.spaces.unpin.kindGoal",
  link: "web.spaces.unpin.kindLink",
  "live-view": "web.spaces.unpin.kindLiveView",
} as const;

type PinError =
  | string
  | {
      messageKey?: WebMessageKey;
      detail?: string;
      fallback: "web.spaces.unpin.failed" | "web.spaces.unpin.undoFailed";
    };

/** What this list has done to a pin, drawn over what the page last read. */
type Row = {
  pin: OverviewAnswers["pins"][number];
  /** Where its row stands, which a reread no longer tells once it is unpinned. */
  at: number;
  unpinned?: boolean;
  pending?: boolean;
  /** Undo is offered until then. */
  until?: number;
  error?: PinError;
};

/** The pins a lead can take off the Overview, each at once and without waiting for Save. */
export function UnpinList({
  namespace,
  space,
  pins,
  phone,
  say,
  reread,
}: {
  /** The namespace's ID. */
  namespace: string;
  space: { id: string; name: string };
  pins: OverviewAnswers["pins"];
  phone: boolean;
  say: (message: ReactNode | ((translate: Translate) => ReactNode)) => void;
  reread: () => void;
}) {
  const t = useTranslations();
  const [changed, setChanged] = useState<Readonly<Record<string, Row>>>({});
  // Closing Edit layout takes the list away, so a later refusal needs a toast.
  const closed = useRef(false);
  useEffect(() => {
    closed.current = false;
    return () => {
      closed.current = true;
    };
  }, []);

  const rows: (Partial<Row> & Pick<Row, "pin">)[] = pins
    .filter(({ id }) => !changed[id])
    .map((pin) => ({ pin }));
  for (const row of Object.values(changed).sort((a, b) => a.at - b.at)) {
    // A pin put back is credited to whoever pressed Undo, which only a reread tells.
    const pin = pins.find(({ id }) => id === row.pin.id) ?? row.pin;
    rows.splice(row.at, 0, { ...row, pin });
  }

  const scope = { namespace, space: space.id };

  function change(row: Row) {
    setChanged((current) => ({ ...current, [row.pin.id]: row }));
  }

  function errorText(
    error: PinError | undefined,
    translate: Translate = t,
  ): string | undefined {
    if (error === undefined || typeof error === "string") return error;
    return refusalText(translate, error) ?? translate(error.fallback);
  }

  /** The write's value once it is done; a refusal stands in the row. */
  async function answer<T>(
    row: Row,
    fallback: "web.spaces.unpin.failed" | "web.spaces.unpin.undoFailed",
    said: "web.spaces.unpin.stillPinned" | "web.spaces.unpin.notRestored",
    write: () => Promise<ActionResult<T>>,
  ) {
    // The row keeps its Undo only where trying again can help.
    const refuse = (error: PinError, final = false) => {
      change({ ...row, until: final ? undefined : row.until, error });
      if (closed.current)
        say((translate) =>
          translate(said, {
            name: `\u2068${row.pin.title}\u2069`,
            reason: errorText(error, translate) ?? translate(fallback),
          }),
        );
    };
    const result = await networkResult(write).catch((thrown: unknown) => {
      refuse({ fallback });
      throw thrown;
    });
    if (result.ok) return result;
    refuse(
      { messageKey: result.messageKey, detail: result.detail, fallback },
      result.code !== "unavailable",
    );
  }

  async function unpin({ pin }: Pick<Row, "pin">, at: number) {
    change({ pin, at, pending: true });
    const input = { ...scope, record: pin.id, idempotencyKey: newKey() };
    const said = "web.spaces.unpin.stillPinned";
    const write = () => unpinAction(input);
    if (!(await answer({ pin, at }, "web.spaces.unpin.failed", said, write)))
      return;
    const until = undoEnd();
    change({ pin, at, unpinned: true, until });
    setTimeout(() => {
      setChanged((current) => {
        const row = current[pin.id];
        // An Undo on its way keeps the row until it is answered.
        return row?.until === until && !row.pending && !row.error
          ? { ...current, [pin.id]: { pin, at, unpinned: true } }
          : current;
      });
    }, undoWindow);
    reread();
  }

  async function undo({ pin }: Pick<Row, "pin">, at: number, until: number) {
    change({ pin, at, unpinned: true, pending: true, until });
    // A row with a write on its way counts as that write will leave it.
    const before = rows
      .slice(0, at)
      .filter((row) => Boolean(row.unpinned) === Boolean(row.pending));
    const input = {
      ...scope,
      record: pin.id,
      version: pin.pinnedVersion,
      kind: pin.kind === "live-view" ? ("live-view" as const) : undefined,
      place: before.length + 1 + pin.hiddenBefore,
      idempotencyKey: newKey(),
      moveKey: newKey(),
    };
    const done = await answer(
      { pin, at, unpinned: true, until },
      "web.spaces.unpin.undoFailed",
      "web.spaces.unpin.notRestored",
      () => repinAction(input),
    );
    if (!done) return;
    // Pinned again but out of its place, the row says why.
    change({ pin, at, error: done.value });
    if (done.value && closed.current) say(done.value);
    reread();
  }

  return (
    <PinnedList
      phone={phone}
      items={rows.flatMap(({ pin, unpinned, pending, until, error }) =>
        unpinned && !until && !error
          ? []
          : {
              id: pin.id,
              name: pin.title,
              kind: t(kindKeys[pin.kind]),
              space: space.name,
              pinnedBy: pin.pinnedBy,
              pinned: !unpinned,
              pending,
              undoUntil: until,
              error: errorText(error),
            },
      )}
      onPinnedChange={(id, pinned) => {
        const at = rows.findIndex((row) => row.pin.id === id);
        const row = rows[at];
        if (!row) return false;
        if (!pinned) void unpin(row, at);
        else if (row.until) void undo(row, at, row.until);
        else return false;
      }}
    />
  );
}
