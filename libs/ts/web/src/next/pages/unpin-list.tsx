"use client";

import { Notice } from "@lorebay/ui/notice";
import { PinnedList } from "@lorebay/ui/pin-button";
import { useState } from "react";

import { newIdempotencyKey } from "../../shell/action-result";
import { unpinAction } from "../actions/space-layout";
import { networkResult } from "./network-result";
import type { OverviewAnswers } from "./overview-data";

const unremoved = "Couldn't unpin. Try again.";
const kinds = {
  entry: "Entry",
  file: "File",
  goal: "Goal",
  link: "Link",
  "live-view": "Live view",
} as const;

/** The pins a lead can take off the Overview, each at once and without waiting for Save. */
export function UnpinList({
  namespace,
  space,
  pins,
  phone,
}: {
  /** The namespace's ID. */
  namespace: string;
  space: { id: string; name: string };
  pins: OverviewAnswers["pins"];
  phone: boolean;
}) {
  const [gone, setGone] = useState<readonly string[]>([]);
  const [error, setError] = useState<string>();

  async function unpin(record: string) {
    const back = (message: string) => {
      setGone((ids) => ids.filter((id) => id !== record));
      setError(message);
    };
    setError(undefined);
    setGone((ids) => [...ids, record]);
    let result;
    try {
      result = await networkResult(() =>
        unpinAction({
          namespace,
          space: space.id,
          record,
          idempotencyKey: newIdempotencyKey(),
        }),
      );
    } catch (thrown) {
      back(unremoved);
      throw thrown;
    }
    if (!result.ok) back(result.detail ?? unremoved);
  }

  return (
    <>
      {error && (
        <Notice tone="danger" role="alert">
          {error}
        </Notice>
      )}
      <PinnedList
        phone={phone}
        items={pins.flatMap(({ id, title, kind, pinnedBy }) =>
          gone.includes(id)
            ? []
            : {
                id,
                name: title,
                kind: kinds[kind],
                space: space.name,
                pinnedBy,
                pinned: true,
              },
        )}
        onPinnedChange={(id, pinned) => {
          if (pinned) return false;
          void unpin(id);
        }}
      />
    </>
  );
}
