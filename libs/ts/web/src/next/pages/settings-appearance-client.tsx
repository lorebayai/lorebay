"use client";

import { useLocale, useTranslations } from "#translator";
import { useRouter } from "next/navigation";
import {
  useActionState,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import type { z } from "zod";

import type { changeAppearance, getAppearance } from "../../api/accounts";
import { routePath } from "../../routes";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import {
  appearanceFromApi,
  appearanceToApi,
  applyRootAppearance,
  sameAppearance,
} from "../../shell/appearance";
import { useAppRefresh } from "../../shell/navigation";
import {
  AppearanceView,
  type AppearancePreferences,
} from "../../views/account/accounts/appearance/appearance-view";
import inboxDark from "../../views/account/accounts/appearance/inbox-dark.jpg";
import {
  LanguageForm,
  type LanguageOption,
} from "../../views/account/accounts/appearance/language-form";
import inboxLight from "../../views/account/accounts/appearance/inbox-light.jpg";
import {
  changeAppearanceAction,
  changeLanguageAction,
  type AppearanceActionResult,
} from "../actions/personal-settings";
import { networkResult } from "./network-result";
import { PersonalSection } from "./personal-section";

type AppearanceData = z.output<typeof getAppearance.answer>;
type AppearancePatch = Omit<
  z.input<typeof changeAppearance.input>,
  | "single_key_shortcuts"
  | "time_zone_offered"
  | "language"
  | "language_detected"
>;

type QueuedPatch = {
  patch: AppearancePatch;
  signature: string;
  previous?: AppearancePreferences;
  next: AppearancePreferences;
  isUndo: boolean;
};

function previewUrl(asset: string | { src: string }): string {
  return typeof asset === "string" ? asset : asset.src;
}

const previews = {
  light: previewUrl(inboxLight),
  dark: previewUrl(inboxDark),
};

function buildAppearancePatch(
  previous: AppearancePreferences,
  next: AppearancePreferences,
): AppearancePatch | null {
  const from = appearanceToApi(previous);
  const to = appearanceToApi(next);
  const patch: AppearancePatch = {};
  if (to.theme !== from.theme) patch.theme = to.theme;
  if (to.motion !== from.motion) patch.motion = to.motion;
  if (to.text !== from.text) patch.text = to.text;
  if (to.underline_links !== from.underline_links) {
    patch.underline_links = to.underline_links;
  }
  return Object.keys(patch).length > 0 ? patch : null;
}

export function SettingsAppearanceClient({
  viewerId,
  title,
  initialAppearance,
  languages,
  languageKey,
}: {
  viewerId: string;
  title: string;
  initialAppearance: AppearanceData;
  languages?: readonly LanguageOption[];
  languageKey?: string;
}) {
  const router = useRouter();
  const locale = useLocale();
  const t = useTranslations();
  const refresh = useAppRefresh();
  const returnPath = routePath("settings_appearance");

  const [confirmed, setConfirmed] = useState(initialAppearance);
  const [preferences, setPreferences] = useState(() =>
    appearanceFromApi(initialAppearance),
  );
  const [prevInitial, setPrevInitial] = useState(initialAppearance);
  const [previous, setPrevious] = useState<AppearancePreferences>();
  const [saveState, setSaveState] = useState<"saved" | "refused">();
  const [refusal, setRefusal] = useState<{
    result: Extract<AppearanceActionResult, { ok: false }>;
    locale: string;
  }>();
  const [canRetrySave, setCanRetrySave] = useState(true);
  const [pendingCount, setPendingCount] = useState(0);

  const pendingRef = useRef(0);
  const optimisticRef = useRef(preferences);
  const confirmedRef = useRef(confirmed);
  const latestInitialRef = useRef(initialAppearance);
  const queueRef = useRef<QueuedPatch[]>([]);
  const drainingRef = useRef(false);
  const pendingRetryRef = useRef<{ signature: string; key: string } | null>(
    null,
  );
  const failedTargetRef = useRef<AppearancePreferences | null>(null);

  useLayoutEffect(() => {
    latestInitialRef.current = initialAppearance;
  }, [initialAppearance]);

  useEffect(() => {
    confirmedRef.current = confirmed;
    optimisticRef.current = preferences;
  }, [confirmed, preferences]);

  useEffect(() => {
    if (pendingRef.current === 0 && saveState === undefined) {
      pendingRetryRef.current = null;
      failedTargetRef.current = null;
    }
  }, [initialAppearance, saveState]);

  if (initialAppearance !== prevInitial) {
    setPrevInitial(initialAppearance);
    if (
      pendingCount === 0 &&
      initialAppearance.revision >= confirmed.revision
    ) {
      const confirmedVisual = appearanceFromApi(confirmed);
      const nextVisual = appearanceFromApi(initialAppearance);
      setConfirmed(initialAppearance);
      if (!sameAppearance(confirmedVisual, nextVisual)) {
        setPreferences(nextVisual);
        setPrevious(undefined);
        setSaveState(undefined);
        setRefusal(undefined);
        setCanRetrySave(true);
      }
    }
  }

  const drainQueue = async () => {
    if (drainingRef.current) return;
    drainingRef.current = true;
    let committedInBatch = false;
    try {
      while (queueRef.current.length > 0) {
        const item = queueRef.current.shift();
        if (!item) break;
        const matchedRetry =
          pendingRetryRef.current?.signature === item.signature
            ? pendingRetryRef.current.key
            : undefined;
        if (!matchedRetry) {
          pendingRetryRef.current = null;
        }
        const idempotencyKey = matchedRetry ?? newIdempotencyKey();

        let result: AppearanceActionResult;
        try {
          result = await networkResult(() =>
            changeAppearanceAction({
              viewerId,
              idempotencyKey,
              returnPath,
              ...item.patch,
            }),
          );
        } catch {
          result = {
            ok: false,
            code: "unavailable",
          };
        }

        if (result.ok) {
          committedInBatch = true;
          pendingRetryRef.current = null;
          failedTargetRef.current = null;
          confirmedRef.current = result.value;
          setConfirmed(result.value);
          pendingRef.current = queueRef.current.length;
          setPendingCount(pendingRef.current);
          if (queueRef.current.length === 0) {
            const synced = appearanceFromApi(result.value);
            optimisticRef.current = synced;
            setPreferences(synced);
            applyRootAppearance(document.documentElement, result.value);
            if (item.isUndo) {
              setPrevious(undefined);
              setSaveState(undefined);
            } else {
              setPrevious(item.previous);
              setSaveState("saved");
            }
            setRefusal(undefined);
            setCanRetrySave(true);
          }
          continue;
        }

        pendingRetryRef.current =
          result.code === "unavailable"
            ? { signature: item.signature, key: idempotencyKey }
            : null;
        failedTargetRef.current = optimisticRef.current;
        queueRef.current = [];
        pendingRef.current = 0;
        setPendingCount(0);
        const latestServer =
          latestInitialRef.current.revision > confirmedRef.current.revision
            ? latestInitialRef.current
            : confirmedRef.current;
        confirmedRef.current = latestServer;
        setConfirmed(latestServer);
        const rollback = appearanceFromApi(latestServer);
        optimisticRef.current = rollback;
        setPreferences(rollback);
        applyRootAppearance(document.documentElement, latestServer);
        setRefusal({ result, locale });
        setCanRetrySave(result.code !== "viewer.changed");
        setSaveState("refused");
        break;
      }
    } finally {
      drainingRef.current = false;
      if (committedInBatch) {
        refresh();
      }
    }
  };

  const enqueueChange = (next: AppearancePreferences, isUndo = false) => {
    const current = optimisticRef.current;
    const patch = buildAppearancePatch(current, next);
    if (!patch) return;
    const previousChoice = isUndo ? undefined : current;
    setSaveState(undefined);
    setRefusal(undefined);
    setCanRetrySave(true);
    optimisticRef.current = next;
    setPreferences(next);
    applyRootAppearance(document.documentElement, appearanceToApi(next));
    queueRef.current.push({
      patch,
      signature: JSON.stringify(patch),
      previous: previousChoice,
      next,
      isUndo,
    });
    pendingRef.current += 1;
    setPendingCount(pendingRef.current);
    void drainQueue();
  };

  return (
    <PersonalSection title={title}>
      {({ compact, offline, frame, guardChange }) => (
        <AppearanceView
          frame={frame}
          compact={compact}
          guardChange={guardChange}
          state={offline ? "offline" : "ready"}
          preferences={preferences}
          languageForm={
            languages &&
            languageKey && (
              <AccountLanguageForm
                options={languages}
                saved={initialAppearance.language ?? ""}
                offline={offline}
                viewerId={viewerId}
                initialKey={languageKey}
              />
            )
          }
          previews={previews}
          saveState={saveState}
          refusalMessage={
            refusal &&
            refusalText(t, {
              messageKey: refusal.result.messageKey,
              detail:
                refusal.locale === locale ? refusal.result.detail : undefined,
            })
          }
          canRetrySave={canRetrySave}
          onChange={guardChange((next) => {
            enqueueChange(next);
          })}
          onRetrySave={guardChange(() => {
            const target = failedTargetRef.current;
            if (target) enqueueChange(target);
          })}
          onUndo={guardChange(() => {
            if (previous) enqueueChange(previous, true);
          })}
          onRetry={refresh}
          onBack={() => {
            router.back();
          }}
        />
      )}
    </PersonalSection>
  );
}

function AccountLanguageForm({
  options,
  saved,
  offline,
  viewerId,
  initialKey,
}: {
  options: readonly LanguageOption[];
  saved: string;
  offline: boolean;
  viewerId: string;
  initialKey: string;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const refresh = useAppRefresh();
  const [state, action, pending] = useActionState(changeLanguageAction, null);
  const refreshed = useRef(state);
  useEffect(() => {
    if (state?.ok && refreshed.current !== state) {
      refreshed.current = state;
      refresh();
    }
  }, [state, refresh]);
  const refusal =
    state && !state.ok && state.locale === locale ? state : undefined;
  return (
    <LanguageForm
      options={options}
      selected={refusal?.submitted ?? saved}
      action={action}
      pending={pending}
      offline={offline}
      refusal={
        !pending && refusal
          ? (refusalText(t, refusal) ??
            t("web.account.appearance.languageRefused"))
          : undefined
      }
    >
      <input type="hidden" name="viewerId" value={viewerId} />
      <input
        type="hidden"
        name="idempotencyKey"
        value={state?.key ?? initialKey}
      />
    </LanguageForm>
  );
}
