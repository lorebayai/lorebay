"use client";

import { useEffect, useLayoutEffect, useRef, useState } from "react";

import type { SetupLink } from "../../api/accounts";
import { setupLinkRefusal } from "../../views/account/accounts/setup-link/setup-link-state";
import {
  SetupLinkView,
  type SetupLinkOffer,
  type SetupLinkRefusal,
  type SetupLinkViewProps,
} from "../../views/account/accounts/setup-link/setup-link-view";
import type { AccountFormAction } from "../../views/account/accounts/sign-up/account-parts";
import type {
  AcceptSetupLinkResult,
  ConfirmSetupLinkResult,
} from "../actions/setup-link";
import { HiddenFields, refusalNotice, useHydrated } from "../auth/auth-forms";
import { useAuthSubmission, useStripCode } from "../auth/use-auth-submission";

export function SetupLinkProblem(props: SetupLinkRefusal) {
  useStripCode();
  return <SetupLinkView {...props} />;
}

export function SetupLinkClient({
  initial,
  email,
  canSend,
  accept,
  confirm,
  switchAccount,
}: {
  initial: {
    offer: SetupLinkOffer;
    revision: number;
    acceptance: SetupLink["acceptance"];
  };
  email?: string;
  canSend: boolean;
  accept: (
    previous: AcceptSetupLinkResult | null,
    form: FormData,
  ) => Promise<AcceptSetupLinkResult>;
  confirm: (
    previous: ConfirmSetupLinkResult | null,
    form: FormData,
  ) => Promise<ConfirmSetupLinkResult>;
  switchAccount: AccountFormAction;
}) {
  const join = useAuthSubmission(accept, { stripCode: true });
  const send = useAuthSubmission(confirm);
  const hydrated = useHydrated();
  const [offline, setOffline] = useState(false);
  const { offer, revision, acceptance } = join.result?.draft ?? initial;
  const [picked, setPicked] = useState<{ revision: number; ids: string[] }>();
  const selected =
    picked?.revision === revision
      ? picked.ids
      : (join.result?.draft?.selected ?? []);
  const refresh = join.result?.draft?.reloadRequired;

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

  if (picked && picked.revision !== revision)
    setPicked({ revision, ids: selected });

  if (join.result?.ok)
    return (
      <SetupLinkOutcome
        state="already_in"
        organization={offer.organization}
        {...join.result.value}
      />
    );
  const refusal = [join.result, send.result].flatMap((failure) => {
    if (failure?.ok !== false) return [];
    return setupLinkRefusal(failure.code, failure.detail) ?? [];
  })[0];
  if (refusal) return <SetupLinkOutcome {...refusal} />;
  const joinNotice =
    join.result?.ok === false &&
    join.result.code === "person.setup_link_changed" &&
    join.result.detail
      ? { tone: "warning" as const, message: join.result.detail }
      : refusalNotice(join.result);

  const confirmControls = { action: send.formAction, onSubmit: send.onSubmit };
  if (send.result?.ok || send.result?.draft === "sent")
    return (
      <SetupLinkOutcome
        state="confirm_sent"
        controls={confirmControls}
        switchAccount={switchAccount}
        offline={offline}
        status={
          send.pending
            ? "sending"
            : send.result.ok && send.result.value === "resent"
              ? "sent"
              : undefined
        }
        notice={refusalNotice(send.result)}
      />
    );

  if (acceptance === "confirm_link_required")
    return (
      <SetupLinkView
        state="another_address"
        email={email}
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
        offline={offline}
        busy={send.pending}
        notice={refusalNotice(send.result) ?? joinNotice}
      />
    );

  return (
    <SetupLinkView
      state="offer"
      offer={{ ...offer, email }}
      busy={join.pending}
      offline={offline}
      notice={joinNotice}
      refresh={refresh}
      native={!hydrated}
      selected={selected}
      onSelectionChange={(id, checked) => {
        setPicked({
          revision,
          ids: checked
            ? [...selected, id]
            : selected.filter((item) => item !== id),
        });
      }}
      controls={{
        action: join.formAction,
        onSubmit: join.onSubmit,
        hidden: <HiddenFields values={{ revision: String(revision) }} />,
      }}
    />
  );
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
