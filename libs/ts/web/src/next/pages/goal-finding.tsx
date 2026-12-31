"use client";

import { useTranslations } from "#translator";
import { useRef, useState } from "react";
import type { GoalRead } from "../../api/goals";
import { isReleased } from "../../capabilities";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import type { SceneNavigation } from "../../shell/route-navigation";
import {
  CheckThisView,
  type CheckFinding,
} from "../../views/spaces/goals/check-this/check-this-view";
import type { GoalCheck } from "../../views/spaces/goals/goal-page/goal-model";
import {
  recordFindingAction,
  reportFindingUploadAction,
} from "../actions/goal";
import { postUploadPart, type StagedStore } from "./upload-part";

type Failure = { kind: "refused" | "failed"; message: string };

type Attempt = {
  marker: string;
  recordKey: string;
  reportKey: string;
  store?: StagedStore;
  received: number;
};

const verdicts = { passed: "pass", failed: "fail" } as const;

function findingInput(finding: CheckFinding, goal: GoalRead) {
  const check = goal.checks.find(({ id }) => id === finding.checkId);
  const verdict = finding.verdict ?? finding.evidenceVerdict;
  const link = /^https?:\/\/\S+$/u.test(finding.note);
  return {
    goal: goal.id,
    check: finding.checkId,
    wording_version: Number(finding.wordingVersion),
    // Core derives a target check's verdict from its reading.
    ...(finding.reading !== undefined && check?.target
      ? { reading: { value: finding.reading, unit: check.target.unit } }
      : verdict && { verdict: verdicts[verdict] }),
    ...(finding.note &&
      (link ? { evidence: finding.note } : { note: finding.note })),
    ...(finding.file && {
      file: { name: finding.file.name, size: finding.file.size },
    }),
  };
}

export function GoalFinding({
  namespaceId,
  scene,
  webBase,
  accountId,
  goal,
  check,
  canWrite,
  phone,
  onClose,
}: {
  namespaceId: string;
  scene: SceneNavigation;
  webBase: string;
  accountId: string;
  goal: GoalRead;
  check: GoalCheck;
  canWrite: boolean;
  phone: boolean;
  onClose: () => void;
}) {
  const t = useTranslations();
  const refresh = useAppRefresh();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<Failure>();
  const [wordingChanged, setWordingChanged] = useState(false);
  const attemptRef = useRef<Attempt | undefined>(undefined);
  const saveFailed: Failure = {
    kind: "failed",
    message: t("web.goals.checkThis.saveFailed", { brand: t("brand") }),
  };

  async function send(finding: CheckFinding): Promise<Failure | undefined> {
    const input = findingInput(finding, goal);
    const file = finding.file;
    const marker = JSON.stringify([input, file?.lastModified]);
    const attempt =
      attemptRef.current?.marker === marker
        ? attemptRef.current
        : {
            marker,
            recordKey: newIdempotencyKey(),
            reportKey: newIdempotencyKey(),
            received: 0,
          };
    attemptRef.current = attempt;
    const target = { namespace: namespaceId, space: scene.spaceId };
    if (!attempt.store) {
      const answer = await recordFindingAction({
        ...target,
        ...input,
        reader: accountId,
        idempotencyKey: attempt.recordKey,
      });
      if (!answer.ok) return refused(answer);
      if (!("state" in answer.value)) return undefined;
      attempt.store = {
        namespaceId: answer.value.namespace_id,
        spaceId: answer.value.space_id,
        fileId: answer.value.file.id,
        storeId: answer.value.id,
      };
      attempt.received = answer.value.received;
    }
    if (!file) return saveFailed;
    while (attempt.received < file.size) {
      const sent = await postUploadPart(
        webBase,
        accountId,
        attempt.store,
        file,
        attempt.received,
      );
      if (!sent.ok) {
        if (!sent.retryable) attemptRef.current = undefined;
        return sent.detail
          ? { kind: "failed", message: sent.detail }
          : saveFailed;
      }
      attempt.received = sent.received;
    }
    const reported = await reportFindingUploadAction({
      ...target,
      reader: accountId,
      file: attempt.store.fileId,
      store: attempt.store.storeId,
      sent: attempt.received,
      idempotencyKey: attempt.reportKey,
    });
    return reported.ok ? undefined : refused(reported);
  }

  function refused(
    answer: Extract<
      Awaited<ReturnType<typeof recordFindingAction>>,
      { ok: false }
    >,
  ): Failure {
    // An unanswered write is sent again with the same keys, so it reads as failed.
    if (answer.code === "unavailable") return saveFailed;
    attemptRef.current = undefined;
    if (answer.code === "goal.check_changed") setWordingChanged(true);
    refresh();
    return {
      kind: "refused",
      message: refusalText(t, answer) ?? saveFailed.message,
    };
  }

  async function save(finding: CheckFinding) {
    setBusy(true);
    setFailure(undefined);
    const failed = await send(finding).catch(() => saveFailed);
    setBusy(false);
    if (failed) {
      setFailure(failed);
      return;
    }
    refresh();
    onClose();
  }

  return (
    <CheckThisView
      {...scene}
      webBase={webBase}
      goalKey={goal.key}
      checkScope={{
        spaceId: scene.spaceId,
        goalKey: goal.key,
        checkId: check.id,
      }}
      check={check}
      goal={<bdi>{goal.title}</bdi>}
      wordingVersion={check.wordingVersion ?? "1"}
      changed={wordingChanged}
      canDecide={check.mayDecide}
      decider={check.decider}
      phone={phone}
      readOnly={!canWrite}
      busy={busy}
      canAttach={
        isReleased("web_uploads", scene.navigation.released) &&
        isReleased("uploads", scene.navigation.released)
      }
      error={failure?.message}
      errorKind={failure?.kind}
      onClose={() => {
        if (!busy) onClose();
      }}
      onSave={(finding) => {
        void save(finding);
      }}
    />
  );
}
