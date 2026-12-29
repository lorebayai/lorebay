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
import { useLocaleScope, type LocaleScope } from "./use-locale-scope";

type AppearanceData = z.output<typeof getAppearance.answer>;
type AppearancePatch = Omit<
  z.input<typeof changeAppearance.input>,
  | "single_key_shortcuts"
  | "time_zone_offered"
  | "language"
  | "language_detected"
>;

type QueuedPatch = {
  idempotencyKey: string;
  patch: AppearancePatch;
  undoPatch?: AppearancePatch;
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

function applyAppearancePatch(
  base: AppearancePreferences,
  patch: AppearancePatch,
): AppearancePreferences {
  return appearanceFromApi({ ...appearanceToApi(base), ...patch });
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
  const scope = useLocaleScope();
  const t = useTranslations();
  const refresh = useAppRefresh();
  const returnPath = routePath("settings_appearance");

  const [confirmed, setConfirmed] = useState(initialAppearance);
  const [preferences, setPreferences] = useState(() =>
    appearanceFromApi(initialAppearance),
  );
  const [prevInitial, setPrevInitial] = useState(initialAppearance);
  const [undoPatch, setUndoPatch] = useState<AppearancePatch>();
  const [saveState, setSaveState] = useState<"saved" | "refused">();
  const [refusal, setRefusal] = useState<{
    result: Extract<AppearanceActionResult, { ok: false }>;
    scope?: LocaleScope;
  }>();
  if (refusal?.scope && refusal.scope !== scope) {
    setRefusal({ result: { ...refusal.result, detail: undefined } });
  }
  const [canRetrySave, setCanRetrySave] = useState(true);
  const [queued, setQueued] = useState(false);

  const optimisticRef = useRef(preferences);
  const confirmedRef = useRef(confirmed);
  const latestInitialRef = useRef(initialAppearance);
  const queueRef = useRef<QueuedPatch[]>([]);
  const drainingRef = useRef(false);

  useLayoutEffect(() => {
    latestInitialRef.current = initialAppearance;
  }, [initialAppearance]);

  useEffect(() => {
    confirmedRef.current = confirmed;
    optimisticRef.current = preferences;
  }, [confirmed, preferences]);

  if (initialAppearance !== prevInitial) {
    setPrevInitial(initialAppearance);
    if (
      (!queued || saveState === "refused") &&
      initialAppearance.revision >= confirmed.revision
    ) {
      const confirmedVisual = appearanceFromApi(confirmed);
      const nextVisual = appearanceFromApi(initialAppearance);
      setConfirmed(initialAppearance);
      if (!sameAppearance(confirmedVisual, nextVisual)) {
        setPreferences(nextVisual);
        if (!queued) {
          setUndoPatch(undefined);
          setSaveState(undefined);
          setRefusal(undefined);
          setCanRetrySave(true);
        }
      }
    }
  }

  const latestServer = () =>
    latestInitialRef.current.revision > confirmedRef.current.revision
      ? latestInitialRef.current
      : confirmedRef.current;

  const showPreferences = (next: AppearancePreferences) => {
    optimisticRef.current = next;
    setPreferences(next);
    applyRootAppearance(document.documentElement, appearanceToApi(next));
  };

  const drainQueue = async () => {
    if (drainingRef.current) return;
    drainingRef.current = true;
    let committedInBatch = false;
    try {
      while (queueRef.current.length > 0) {
        const item = queueRef.current[0];
        if (!item) break;

        let result: AppearanceActionResult;
        try {
          result = await networkResult(() =>
            changeAppearanceAction({
              viewerId,
              idempotencyKey: item.idempotencyKey,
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
          queueRef.current.shift();
          confirmedRef.current = result.value;
          setConfirmed(result.value);
          if (queueRef.current.length === 0) {
            const synced = appearanceFromApi(result.value);
            optimisticRef.current = synced;
            setPreferences(synced);
            applyRootAppearance(document.documentElement, result.value);
            setUndoPatch(item.undoPatch);
            setSaveState(item.undoPatch ? "saved" : undefined);
            setRefusal(undefined);
            setCanRetrySave(true);
            setQueued(false);
          }
          continue;
        }

        if (result.code === "viewer.changed") {
          queueRef.current = [];
        } else if (result.code !== "unavailable") {
          queueRef.current[0] = {
            ...item,
            idempotencyKey: newIdempotencyKey(),
          };
        }
        const server = latestServer();
        confirmedRef.current = server;
        setConfirmed(server);
        showPreferences(appearanceFromApi(server));
        setRefusal({ result, scope });
        setCanRetrySave(result.code !== "viewer.changed");
        setSaveState("refused");
        setQueued(queueRef.current.length > 0);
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
    if (!drainingRef.current && queueRef.current.length > 0) {
      const target = appearanceToApi(next);
      for (const item of queueRef.current) {
        if (item.patch.theme !== undefined) patch.theme = target.theme;
        if (item.patch.motion !== undefined) patch.motion = target.motion;
        if (item.patch.text !== undefined) patch.text = target.text;
        if (item.patch.underline_links !== undefined) {
          patch.underline_links = target.underline_links;
        }
      }
      queueRef.current = [];
    }
    const nextUndo = isUndo
      ? undefined
      : (buildAppearancePatch(next, current) ?? undefined);
    setSaveState(undefined);
    setRefusal(undefined);
    setCanRetrySave(true);
    setUndoPatch(undefined);
    showPreferences(next);
    queueRef.current.push({
      idempotencyKey: newIdempotencyKey(),
      patch,
      undoPatch: nextUndo,
    });
    setQueued(true);
    void drainQueue();
  };

  const retrySave = () => {
    if (drainingRef.current || queueRef.current.length === 0) return;
    const server = latestServer();
    confirmedRef.current = server;
    setConfirmed(server);
    let next = appearanceFromApi(server);
    for (const item of queueRef.current) {
      next = applyAppearancePatch(next, item.patch);
    }
    setSaveState(undefined);
    setRefusal(undefined);
    setCanRetrySave(true);
    showPreferences(next);
    setQueued(true);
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
                key={JSON.stringify([initialAppearance.language, scope.locale])}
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
          refusalMessage={refusal && refusalText(t, refusal.result)}
          canRetrySave={canRetrySave}
          onChange={guardChange((next) => {
            enqueueChange(next);
          })}
          onRetrySave={guardChange(retrySave)}
          onUndo={guardChange(() => {
            if (undoPatch) {
              enqueueChange(
                applyAppearancePatch(optimisticRef.current, undoPatch),
                true,
              );
            }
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
  const refusal = state && !state.ok ? state : undefined;
  return (
    <LanguageForm
      autoSubmit
      options={options}
      selected={refusal?.submitted ?? saved}
      action={action}
      pending={pending}
      offline={offline}
      refusal={
        !pending && refusal
          ? (refusalText(t, {
              messageKey: refusal.messageKey,
              detail: refusal.locale === locale ? refusal.detail : undefined,
            }) ?? t("web.account.appearance.languageRefused"))
          : undefined
      }
    >
      <input type="hidden" name="viewerId" value={viewerId} />
      <input
        type="hidden"
        name="idempotencyKey"
        value={state?.nextKey ?? initialKey}
      />
    </LanguageForm>
  );
}
