"use client";

import { isRedirectError } from "next/dist/client/components/redirect-error";
import { useTranslations } from "#translator";
import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { refusalText } from "../../shell/action-result";
import { SignOutGuard } from "../../shell/sign-out-guard";
import {
  announceSignOut,
  signOutTarget,
  useSignOutRedirect,
} from "../../shell/sign-out-signal";

import { setupLinkRefusal } from "../../views/account/accounts/setup-link/setup-link-state";
import {
  SetupLinkView,
  type SetupLinkRefusal,
  type SetupLinkViewProps,
} from "../../views/account/accounts/setup-link/setup-link-view";
import type {
  AcceptSetupLink,
  AcceptSetupLinkResult,
  ConfirmSetupLinkResult,
  OfferDraft,
} from "../actions/setup-link";
import { HiddenFields, refusalNotice, useHydrated } from "../auth/auth-forms";
import { acceptAttempt, submissionKey } from "../auth/setup-link-submission";
import { useAuthSubmission } from "../auth/use-auth-submission";
import { networkResult } from "./network-result";

async function submitJoin(
  action: AcceptSetupLink,
  previous: AcceptSetupLinkResult | null,
  form: FormData,
): Promise<AcceptSetupLinkResult> {
  const attempt =
    form.get("refresh") === "yes"
      ? undefined
      : acceptAttempt(form, previous?.attempt);
  if (attempt) form.set("idempotencyKey", attempt.key);
  const response = await networkResult(async () => ({
    ok: true as const,
    value: await action(previous, form),
  }));
  return response.ok
    ? response.value
    : { ...response, draft: previous?.draft, attempt };
}

type ConfirmAction = (
  previous: ConfirmSetupLinkResult | null,
  form: FormData,
) => Promise<ConfirmSetupLinkResult>;

async function submitConfirmation(
  basePath: string,
  action: ConfirmAction,
  previous: ConfirmSetupLinkResult | null,
  form: FormData,
): Promise<ConfirmSetupLinkResult> {
  const key = submissionKey(form, previous?.key);
  const switching = form.get("switchAccount") === "yes";
  if (!switching) form.set("idempotencyKey", key);
  const response = await networkResult(async () => {
    try {
      return { ok: true as const, value: await action(previous, form) };
    } catch (error) {
      if (switching && isRedirectError(error)) announceSignOut(basePath);
      throw error;
    }
  });
  return response.ok
    ? response.value
    : {
        ...response,
        key: switching ? previous?.key : key,
        draft: previous?.ok || previous?.draft === "sent" ? "sent" : undefined,
      };
}

export function SetupLinkClient({
  webBase,
  reader,
  returnPath,
  initial,
  initialRefusal,
  canSend,
  acceptAction,
  confirmAction,
}: {
  webBase: string;
  reader: string;
  returnPath: string;
  initial?: OfferDraft;
  initialRefusal?: SetupLinkRefusal;
  canSend: boolean;
  acceptAction: AcceptSetupLink;
  confirmAction: ConfirmAction;
}) {
  const t = useTranslations();
  const hydrated = useHydrated();
  const { basePath } = signOutTarget(webBase);
  const signOut = useSignOutRedirect(webBase, { reader, returnPath });
  const join = useAuthSubmission(
    hydrated
      ? (previous, form) =>
          submitJoin(previous?.draft?.submit ?? acceptAction, previous, form)
      : acceptAction,
    { stripCode: true },
  );
  const send = useAuthSubmission(
    hydrated
      ? (previous, form) =>
          submitConfirmation(basePath, confirmAction, previous, form)
      : confirmAction,
  );
  const [switchPressed, setSwitchPressed] = useState(false);
  const [offline, setOffline] = useState(false);
  const noticeRef = useRef<HTMLDivElement>(null);
  const openSpacesRef = useRef<HTMLDetailsElement>(null);
  const draft = join.result?.draft ?? initial;
  const [picked, setPicked] = useState<{ draft: OfferDraft; ids: string[] }>();
  const selected =
    picked?.draft === draft ? (picked?.ids ?? []) : (draft?.selected ?? []);
  const refreshed =
    !offline &&
    join.result?.ok === false &&
    join.result.code === "person.setup_link_changed" &&
    !join.result.draft?.refresh
      ? join.result
      : null;

  useLayoutEffect(() => {
    if (!refreshed) return;
    if (openSpacesRef.current) openSpacesRef.current.open = true;
    noticeRef.current?.focus();
  }, [refreshed]);

  useEffect(() => {
    // Isolated browsers can open the page with navigator.onLine already false.
    const disconnected = () => {
      setOffline(true);
    };
    const connected = () => {
      setOffline(false);
    };
    window.addEventListener("offline", disconnected);
    window.addEventListener("online", connected);
    return () => {
      window.removeEventListener("offline", disconnected);
      window.removeEventListener("online", connected);
    };
  }, []);

  function renderBody() {
    if (join.result?.ok) {
      const result = join.result.value;
      if (result.state === "joined") return <SetupLinkOutcome {...result} />;
      const { message, messageValues, organization, href } = result;
      return (
        <SetupLinkOutcome
          state="already_in"
          organization={organization}
          href={href}
          skippedSpaces={result.skippedSpaces}
          message={
            messageValues
              ? t.rich("web.account.setupLink.alreadyIn", {
                  name: () => <bdi>{messageValues.name}</bdi>,
                  org: () => <bdi>{messageValues.org}</bdi>,
                })
              : message
          }
        />
      );
    }
    const refusal = [join.result, send.result].flatMap((failure) => {
      if (failure?.ok !== false) return [];
      return setupLinkRefusal(failure.code, failure.detail) ?? [];
    })[0];
    if (refusal) return <SetupLinkOutcome {...refusal} />;
    const confirmation = (switchAccount: boolean) => ({
      action: send.formAction,
      onSubmit: (event: Parameters<typeof send.onSubmit>[0]) => {
        send.onSubmit(event);
        if (!event.defaultPrevented) setSwitchPressed(switchAccount);
      },
    });
    const confirmControls = confirmation(false);
    const switchAccount = {
      ...confirmation(true),
      hidden: <HiddenFields values={{ switchAccount: "yes" }} />,
    };
    const switching = send.pending && switchPressed;
    const sending = send.pending && !switchPressed;
    if (send.result?.ok || send.result?.draft === "sent")
      return (
        <SetupLinkOutcome
          state="confirm_sent"
          controls={confirmControls}
          switchAccount={switchAccount}
          switching={switching}
          offline={offline}
          status={
            sending
              ? "sending"
              : send.result.ok && send.result.value === "resent"
                ? "sent"
                : undefined
          }
          notice={refusalNotice(send.result)}
        />
      );

    if (!draft) return initialRefusal && <SetupLinkView {...initialRefusal} />;
    const { offer, acceptance, refresh } = draft;
    const joinNotice =
      join.result?.ok === false &&
      join.result.code === "person.setup_link_changed"
        ? {
            tone: "warning" as const,
            message:
              refusalText(t, join.result) ?? t("web.account.setupLink.changed"),
          }
        : refusalNotice(join.result);

    if (acceptance === "confirm_link_required")
      return (
        <SetupLinkView
          state="another_address"
          email={offer.email}
          controls={
            canSend &&
            !(
              send.result?.ok === false &&
              send.result.code === "server.feature_unsupported"
            )
              ? confirmControls
              : undefined
          }
          switchAccount={switchAccount}
          switching={switching}
          offline={offline}
          busy={sending}
          notice={refusalNotice(send.result) ?? joinNotice}
          noticeRef={noticeRef}
        />
      );

    return (
      <SetupLinkView
        state="offer"
        offer={offer}
        busy={join.pending}
        offline={offline}
        notice={joinNotice}
        noticeRef={noticeRef}
        reviewOpenSpaces={refreshed !== null}
        openSpacesRef={openSpacesRef}
        refresh={refresh !== undefined}
        native={!hydrated}
        selected={selected}
        onSelectionChange={(id, checked) => {
          setPicked({
            draft,
            ids: checked
              ? [...selected, id]
              : selected.filter((item) => item !== id),
          });
        }}
        controls={{
          action: join.formAction,
          onSubmit: join.onSubmit,
          hidden: (
            <HiddenFields values={{ revision: String(draft.revision) }} />
          ),
        }}
      />
    );
  }

  return <SignOutGuard state={signOut}>{renderBody()}</SignOutGuard>;
}

function SetupLinkOutcome(props: SetupLinkViewProps) {
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const heading = root.current?.querySelector("h1");
    if (!heading) return;
    heading.tabIndex = -1;
    heading.focus({ preventScroll: true });
  }, [props.state]);
  return (
    <div ref={root}>
      <SetupLinkView {...props} />
    </div>
  );
}
