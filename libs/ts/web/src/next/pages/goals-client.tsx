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
  remapCheckServerErrors,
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
  periodToday: string;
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
    ...(draft.period ? { period: draft.period } : { due: draft.due ?? "" }),
    ...(draft.constraints ? { constraints: draft.constraints } : {}),
    ...(cadence ? { cadence } : {}),
    checks: draft.checks.map((c) => ({
      wording: c.title,
      ...(c.finding ? { evidence_needed: c.finding } : {}),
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

export function GoalsClient({
  namespaceId,
  spaceName,
  scene,
  webBase,
  reader,
  readerId,
  goals,
  members,
  today,
  periodToday,
  query,
  canSet,
  openNew,
  closed,
  spaceBanner,
}: GoalsClientProps) {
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
  const attemptRef = useRef<{ fingerprint: string; key: string } | undefined>(
    undefined,
  );

  function handleDialog(next?: GoalListDialog) {
    if (pending) return;
    setServerErrors({});
    setSubmitError(undefined);
    attemptRef.current = undefined;
    setDialog(next);
    if (!next && shown.new === "1") change({ new: undefined });
  }

  async function handleCreate(
    draft: GoalSetupDraft,
    fields?: {
      checks: readonly { formKey?: number; draftIndex?: number }[];
    },
  ) {
    if (submittingRef.current || !canSet) return;
    submittingRef.current = true;
    setPending(true);
    setSubmitError(undefined);
    const fingerprint = JSON.stringify(draft);
    const key =
      attemptRef.current?.fingerprint === fingerprint
        ? attemptRef.current.key
        : newIdempotencyKey();
    attemptRef.current = { fingerprint, key };
    try {
      const result = await networkResult(() =>
        setGoalAction(buildPayload(namespaceId, scene.spaceId, draft, key)),
      );
      if (result.ok) {
        attemptRef.current = undefined;
        setDialog(undefined);
        setServerErrors({});
        const goalHref = sceneRouteHref(
          webBase,
          scene,
          "goal",
          result.value.key,
        );
        if (goalHref) router.push(goalHref);
        else refresh();
        return;
      }
      if (result.code !== "unavailable") attemptRef.current = undefined;
      const mapped = mapGoalSetupRefusal({
        code: result.code,
        detail: refusalText(t, result),
        fieldErrors: "fieldErrors" in result ? result.fieldErrors : undefined,
      });
      const draftIndices =
        fields?.checks.map((check, i) => check.draftIndex ?? i) ?? [];
      const formKeys =
        fields?.checks.map((check, i) => check.formKey ?? i + 1) ?? [];
      const remapped = remapCheckServerErrors(
        mapped.serverErrors,
        draftIndices,
        formKeys,
      );
      setServerErrors(remapped);
      setServerErrorsVersion((v) => v + 1);
      setSubmitError(
        mapped.submitError ??
          (!Object.values(remapped).some(Boolean)
            ? t("web.goalPages.list.createUnavailable", { brand: t("brand") })
            : undefined),
      );
      if (createRefreshCodes.has(result.code)) refresh();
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
              periodToday,
              members,
              allowCheckKinds: false,
              showBudgetUnit: true,
              pending,
              serverErrors,
              serverErrorsVersion,
              submitError,
              onClearServerError: (field) => {
                setServerErrors((cur) =>
                  cur[field] ? { ...cur, [field]: undefined } : cur,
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
      onCreate={(draft, fields) => {
        void handleCreate(draft, fields);
      }}
      onRetry={refresh}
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
