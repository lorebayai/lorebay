"use client";

import { useTranslations } from "#translator";
import { useActionState, useLayoutEffect, useRef, useState } from "react";

import {
  UnsubscribeView,
  type UnsubscribeCategory,
} from "../../views/catch-up/notifications/unsubscribe/unsubscribe-view";
import type { RouteNavigation } from "../../shell/route-navigation";
import type { UnsubscribeState } from "../actions/unsubscribe";

type FormAction = () => Promise<UnsubscribeState>;

export function UnsubscribeClient({
  category,
  settingsHref,
  navigation,
  webBase,
  confirmOff,
  keep,
  keptOff,
}: {
  category: UnsubscribeCategory;
  settingsHref?: string;
  navigation: RouteNavigation;
  webBase: string;
  confirmOff: FormAction;
  keep: FormAction;
  keptOff: FormAction;
}) {
  const t = useTranslations();
  const [confirmed, turnOff, confirming] = useActionState(confirmOff, null);
  const [kept, keepAction, keeping] = useActionState(keep, null);
  const [afterKeep, turnOffAfterKeep, turningOffAfterKeep] = useActionState(
    keptOff,
    null,
  );
  const terminal =
    confirmed?.screen === "off" || confirmed?.screen === "invalid"
      ? confirmed
      : afterKeep?.screen === "off" || afterKeep?.screen === "invalid"
        ? afterKeep
        : undefined;
  const [settled, setSettled] = useState({
    confirmed,
    kept,
    afterKeep,
    latest: afterKeep ?? kept ?? confirmed,
  });
  if (
    settled.confirmed !== confirmed ||
    settled.kept !== kept ||
    settled.afterKeep !== afterKeep
  )
    setSettled({
      confirmed,
      kept,
      afterKeep,
      latest:
        settled.afterKeep !== afterKeep
          ? afterKeep
          : settled.kept !== kept
            ? kept
            : confirmed,
    });
  const result = terminal ?? settled.latest;
  const screen = result?.screen ?? "confirm";
  const root = useRef<HTMLDivElement>(null);
  const arrived = useRef(false);

  useLayoutEffect(() => {
    const heading = root.current?.querySelector("h1");
    if (arrived.current && heading) {
      heading.tabIndex = -1;
      heading.focus({ preventScroll: true });
    }
    arrived.current = true;
  }, [screen]);

  const settings = { settingsHref, navigation, webBase };
  const submission =
    confirming || keeping || turningOffAfterKeep ? "busy" : undefined;
  const error =
    result && "messageKey" in result
      ? t(result.messageKey, { brand: t("brand") })
      : undefined;

  return (
    <div ref={root}>
      {screen === "confirm" && (
        <UnsubscribeView
          {...settings}
          state="confirm"
          category={category}
          unsubscribeAction={turnOff}
          keepAction={keepAction}
          submission={submission}
          error={error}
        />
      )}
      {screen === "kept" && (
        <UnsubscribeView
          {...settings}
          state="kept"
          category={category}
          unsubscribeAction={turnOffAfterKeep}
          submission={submission}
          error={error}
        />
      )}
      {screen === "off" && (
        <UnsubscribeView {...settings} state="off" category={category} />
      )}
      {screen === "invalid" && (
        <UnsubscribeView {...settings} state="invalid" />
      )}
    </div>
  );
}
