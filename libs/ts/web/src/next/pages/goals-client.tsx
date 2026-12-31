"use client";

import { useTranslations } from "#translator";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { useRouter } from "next/navigation";
import { useRef, useState, type ReactNode } from "react";
import { routePath } from "../../routes";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import {
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import {
  GoalsListView,
  type GoalListDialog,
} from "../../views/spaces/goals/goals-list/goals-list-view";
import type { GoalListGoal } from "../../views/spaces/goals/goals-list/goals-list-model";
import type {
  GoalSetupDraft,
  GoalSetupServerErrors,
} from "../../views/spaces/goals/new-goal/goal-setup-view";
import { setGoalAction, type SetGoalActionInput } from "../actions/goal";
import {
  cadenceToApi,
  fromGoalListAddress,
  goalsSearch,
  mapGoalSetupRefusal,
  toGoalListAddress,
  type GoalsQuery,
} from "./goals-data";
import { networkResult } from "./network-result";
import { refreshErrorCodes } from "./request-decision";
import { useAddressQuery } from "./use-address-query";
import { usePhone } from "./use-phone";

const createRefreshCodes = new Set([
  ...refreshErrorCodes,
  "space.archived",
  "space.held",
  "access.role_not_allowed",
  "not_found.generic",
]);

export interface GoalsClientProps {
  namespaceId: string;
  spaceName: string;
  scene: SceneNavigation;
  webBase: string;
  reader: string;
  readerId: string;
  goals: readonly GoalListGoal[];
  members: readonly { id: string; name: string }[];
  today: string;
  query: GoalsQuery;
  canSet: boolean;
  openNew: boolean;
  closed: boolean;
  spaceBanner?: ReactNode;
}

function buildPayload(
  namespaceId: string,
  spaceId: string,
  draft: GoalSetupDraft,
  idempotencyKey: string,
): SetGoalActionInput {
  const cadence = draft.cadence ? cadenceToApi[draft.cadence] : undefined;
  return {
    namespace: namespaceId,
    space: spaceId,
    idempotencyKey,
    title: draft.name,
    outcome: draft.outcome,
    due: draft.due ?? "",
    ...(draft.constraints ? { constraints: draft.constraints } : {}),
    ...(cadence ? { cadence } : {}),
    checks: draft.checks.map((check) => ({
      wording: check.title,
      ...(check.finding ? { evidence_needed: check.finding } : {}),
      ...(check.target
        ? {
            kind: "target" as const,
            target: {
              name: check.target.name ?? check.title,
              unit: check.target.unit,
              direction: check.target.direction,
              baseline: check.target.baseline,
              target: check.target.target,
            },
          }
        : check.decider
          ? { kind: "judgment" as const, decider: check.decider }
          : {}),
    })),
    ...(draft.budget !== undefined && draft.budgetUnit
      ? { budget: { amount: draft.budget, unit: draft.budgetUnit } }
      : {}),
    ...(draft.gate
      ? { gates: [{ wording: draft.gate.action, person: draft.gate.approver }] }
      : {}),
    ...(draft.offer ? { offer_to: draft.offer } : {}),
  };
}

export function GoalsClient(props: GoalsClientProps) {
  const {
    namespaceId,
    spaceName,
    scene,
    webBase,
    reader,
    readerId,
    goals,
    members,
    today,
    query,
    canSet,
    openNew,
    closed,
    spaceBanner,
  } = props;
  const t = useTranslations();
  const router = useRouter();
  const refresh = useAppRefresh();
  const phone = usePhone();
  const [shown, change] = useAddressQuery(query, goalsSearch);
  const [dialog, setDialog] = useState<GoalListDialog | undefined>(
    openNew ? { kind: "create" } : undefined,
  );
  const [pending, setPending] = useState(false);
  const [serverErrors, setServerErrors] = useState<GoalSetupServerErrors>({});
  const [serverErrorsVersion, setServerErrorsVersion] = useState(0);
  const [submitError, setSubmitError] = useState<string>();
  const submittingRef = useRef(false);
  const lastDraftRef = useRef<string | undefined>(undefined);
  const keyRef = useRef<string | undefined>(undefined);

  function resetAttempt() {
    lastDraftRef.current = undefined;
    keyRef.current = undefined;
  }

  function handleDialog(next?: GoalListDialog) {
    if (pending) return;
    setServerErrors({});
    setSubmitError(undefined);
    resetAttempt();
    setDialog(next);
    if (!next && shown.new === "1") change({ new: undefined });
  }

  async function handleCreate(draft: GoalSetupDraft) {
    if (submittingRef.current || !canSet) return;
    submittingRef.current = true;
    setPending(true);
    setSubmitError(undefined);
    const fingerprint = JSON.stringify(draft);
    const key =
      lastDraftRef.current === fingerprint && keyRef.current
        ? keyRef.current
        : newIdempotencyKey();
    lastDraftRef.current = fingerprint;
    keyRef.current = key;
    const payload = buildPayload(namespaceId, scene.spaceId, draft, key);
    try {
      const result = await networkResult(() => setGoalAction(payload));
      if (result.ok) {
        resetAttempt();
        setDialog(undefined);
        setServerErrors({});
        router.push(
          sceneRouteHref(webBase, scene, "goal", result.value.key) ??
            routePath("goal", {
              namespace: scene.namespace,
              space: result.value.space.slug,
              key: result.value.key,
            }),
        );
        return;
      }
      if (result.code !== "unavailable") resetAttempt();
      const mapped = mapGoalSetupRefusal(
        {
          code: result.code,
          detail: refusalText(t, result),
          fieldErrors: "fieldErrors" in result ? result.fieldErrors : undefined,
        },
        payload.checks.length,
      );
      setServerErrors(mapped.serverErrors);
      setServerErrorsVersion((v) => v + 1);
      setSubmitError(
        mapped.submitError ??
          (!Object.values(mapped.serverErrors).some(Boolean)
            ? t("web.goalPages.list.createUnavailable", { brand: t("brand") })
            : undefined),
      );
      if (createRefreshCodes.has(result.code)) router.refresh();
    } catch {
      setSubmitError(
        t("web.goalPages.list.createUnavailable", { brand: t("brand") }),
      );
    } finally {
      submittingRef.current = false;
      setPending(false);
    }
  }

  return (
    <GoalsListView
      {...scene}
      webBase={webBase}
      phone={phone}
      space={spaceName}
      reader={reader}
      readerId={readerId}
      goals={goals}
      today={today}
      address={toGoalListAddress(shown)}
      blockedReason={closed ? t("web.goalPages.list.readOnly") : undefined}
      readOnlyNotice={
        closed ? (
          <CapabilityLine cause="read-only">
            {t("web.goalPages.list.readOnly")}
          </CapabilityLine>
        ) : undefined
      }
      spaceBanner={spaceBanner}
      dialog={dialog}
      create={
        canSet
          ? {
              ownerId: readerId,
              today,
              members,
              allowRepeating: false,
              showBudgetUnit: true,
              pending,
              serverErrors,
              serverErrorsVersion,
              submitError,
              onClearServerError: (field) => {
                setServerErrors((current) =>
                  current[field] ? { ...current, [field]: undefined } : current,
                );
              },
            }
          : undefined
      }
      onAddress={(next) => {
        change(fromGoalListAddress(next));
      }}
      onDialog={handleDialog}
      onOpenGoal={(goal) => {
        const href = sceneRouteHref(webBase, scene, "goal", goal.key);
        if (href) router.push(href);
      }}
      onCreate={(draft) => {
        void handleCreate(draft);
      }}
      onRetry={() => {
        refresh();
      }}
      onBack={() => {
        router.push(
          routePath("space", {
            namespace: scene.namespace,
            space: scene.spaceSlug,
          }),
        );
      }}
    />
  );
}
