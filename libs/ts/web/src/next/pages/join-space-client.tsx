"use client";

import { useTranslations } from "#translator";
import { announce, type WriteOutcome } from "@lorebay/ui/outcome-line";
import type { DirectorySpace } from "@lorebay/ui/space-card";
import { useRouter } from "next/navigation";
import { startTransition, useRef, useState } from "react";

import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { JoinSpaceView } from "../../views/spaces/spaces/join-space/join-space-view";
import { joinSpaceAction } from "../actions/space";
import { networkResult } from "./network-result";
import { usePhone } from "./use-phone";

export function JoinSpaceClient({
  namespace,
  space,
  linked,
  frame = "shell",
  reload = false,
}: {
  namespace: string;
  space: DirectorySpace;
  linked: boolean;
  frame?: "shell" | "standalone";
  reload?: boolean;
}) {
  const t = useTranslations();
  const router = useRouter();
  const phone = usePhone();
  const [outcome, setOutcome] = useState<WriteOutcome>();
  const pending = useRef(false);
  const attempt = useRef<string | undefined>(undefined);

  async function join() {
    if (pending.current) return;
    pending.current = true;
    const key = (attempt.current ??= newIdempotencyKey());
    setOutcome({ kind: "pending" });
    try {
      const result = await networkResult(() =>
        joinSpaceAction({ namespace, space: space.id, idempotencyKey: key }),
      );
      // The refresh replaces this page with the space, so Join stays pending until then.
      if (result.ok) {
        announce(
          t("web.spaces.joinSpace.joined", {
            name: `\u2068${space.name}\u2069`,
          }),
        );
        if (reload) {
          window.location.reload();
          return;
        }
        startTransition(() => {
          router.refresh();
        });
        return;
      }
      pending.current = false;
      const unresolved = result.code === "unavailable";
      if (!unresolved) attempt.current = undefined;
      setOutcome({
        kind: unresolved ? "unknown" : "refused",
        message: refusalText(t, result),
      });
      if (result.code === "not_found.generic") router.refresh();
    } catch (error) {
      // A gateway error page rejects the action, and the join may have landed.
      pending.current = false;
      setOutcome({
        kind: "unknown",
        message: t("web.spaces.joinSpace.unavailable", { brand: t("brand") }),
      });
      throw error;
    }
  }

  return (
    <JoinSpaceView
      space={space}
      linked={linked}
      frame={frame}
      outcome={outcome}
      phone={phone}
      onJoin={() => {
        void join();
      }}
    />
  );
}
