import { Button } from "@lorebay/ui/button";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import {
  FocusedPageFacts,
  FocusedPageLead,
  FocusedPageLoading,
} from "@lorebay/ui/focused-page";
import { Seal } from "@lorebay/ui/seal";
import { useId, type Ref } from "react";

import type { SpaceMemberRole } from "../../../../api/space-members";
import { EmailAddress } from "../../../../shell/dialog-parts";
import {
  AccountAlert,
  AccountFocused,
  AccountLink,
  type AccountFormControls,
  type AccountNotice,
} from "../sign-up/account-parts";
import { EmailSentView, type ResendEmail } from "../sign-up/email-link-view";
import styles from "./setup-link-view.module.css";

const roleLabels = {
  admin: "Admin",
  member: "Member",
  owner: "Owner",
  contributor: "Contributor",
  viewer: "Viewer",
};

export type SetupLinkSpace = {
  id: string;
  name: string;
  role: SpaceMemberRole;
};

export type SetupLinkOffer = {
  organization: string;
  role: "admin" | "member";
  expires: string;
  email?: string;
  spaces?: readonly SetupLinkSpace[];
  openSpaces?: readonly SetupLinkSpace[];
};

type SwitchAccount = {
  switchAccount: AccountFormControls;
  switching?: boolean;
};
type Submission = {
  busy?: boolean;
  notice?: AccountNotice;
  noticeRef?: Ref<HTMLDivElement>;
  offline?: boolean;
};

export type SetupLinkViewProps =
  | (Submission & {
      state: "offer";
      offer: SetupLinkOffer;
      controls: AccountFormControls;
      selected?: readonly string[];
      onSelectionChange?: (id: string, checked: boolean) => void;
      native?: boolean;
      refresh?: boolean;
    })
  | (Submission &
      SwitchAccount & {
        state: "another_address";
        email?: string;
        controls?: AccountFormControls;
      })
  | (SwitchAccount & {
      state: "confirm_sent";
      controls: AccountFormControls;
      status?: ResendEmail["status"];
      notice?: AccountNotice;
      offline?: boolean;
    })
  | { state: "already_in"; organization: string; message: string; href: string }
  | (SetupLinkRefusal & { signInHref?: string })
  | { state: "loading" };

export type SetupLinkRefusal = {
  state: "ended" | "not_offered" | "personal_namespace";
  sentence?: string;
};

function SpaceName({ space }: { space: SetupLinkSpace }) {
  return (
    <span className={styles.spaceDetails}>
      <bdi>{space.name}</bdi>
      <span className={styles.role}>{roleLabels[space.role]}</span>
    </span>
  );
}

function JoinOffer({
  offer,
  controls,
  selected = [],
  onSelectionChange,
  native,
  busy,
  notice,
  noticeRef,
  offline,
  refresh,
}: Extract<SetupLinkViewProps, { state: "offer" }>) {
  const formId = useId();
  const spacesTitle = useId();
  return (
    <AccountFocused
      title={`Join ${offer.organization}`}
      actionLayout="stack"
      primaryAction={
        <Button
          form={formId}
          name={refresh ? "refresh" : undefined}
          value={refresh ? "yes" : undefined}
          type="submit"
          size="lg"
          variant="primary"
          loading={busy}
          loadingLabel={refresh ? "Checking…" : "Joining…"}
          disabled={offline}
        >
          {refresh ? "Check again" : "Accept"}
        </Button>
      }
    >
      <form
        className={styles.offer}
        id={formId}
        action={controls.action}
        onSubmit={controls.onSubmit}
      >
        {controls.hidden}
        <AccountAlert notice={notice} offline={offline} ref={noticeRef} />
        <FocusedPageFacts
          rows={[
            ["Role", roleLabels[offer.role]],
            ["Expires", offer.expires],
            ...(offer.email
              ? ([
                  ["Signed in as", <EmailAddress address={offer.email} />],
                ] as const)
              : []),
          ]}
        />
        {offer.spaces && offer.spaces.length > 0 && (
          <section className={styles.spaces} aria-labelledby={spacesTitle}>
            <h2 id={spacesTitle}>Included spaces</h2>
            <ul role="list">
              {offer.spaces.map((space) => (
                <li key={space.id}>
                  <SpaceName space={space} />
                </li>
              ))}
            </ul>
          </section>
        )}
        {offer.openSpaces && offer.openSpaces.length > 0 && (
          <fieldset className={styles.spaces} disabled={busy || offline}>
            <legend>Open spaces</legend>
            {offer.openSpaces.map((space) => {
              const checked = selected.includes(space.id);
              return (
                <label key={space.id} className={styles.option}>
                  {native ? (
                    <input
                      className={styles.nativeCheckbox}
                      type="checkbox"
                      name="spaces"
                      value={space.id}
                      defaultChecked={checked}
                      onChange={(event) =>
                        onSelectionChange?.(
                          space.id,
                          event.currentTarget.checked,
                        )
                      }
                    />
                  ) : (
                    <Checkbox
                      name="spaces"
                      value={space.id}
                      checked={checked}
                      onCheckedChange={(next) =>
                        onSelectionChange?.(space.id, next === true)
                      }
                    >
                      <CheckboxIndicator />
                    </Checkbox>
                  )}
                  <SpaceName space={space} />
                </label>
              );
            })}
          </fieldset>
        )}
      </form>
    </AccountFocused>
  );
}

function AnotherAddress({
  email,
  controls,
  switchAccount,
  switching,
  busy,
  notice,
  noticeRef,
  offline,
}: Extract<SetupLinkViewProps, { state: "another_address" }>) {
  const confirmForm = useId();
  const switchForm = useId();
  const switchButton = (
    <Button
      form={switchForm}
      type="submit"
      size="lg"
      variant={controls ? "secondary" : "primary"}
      disabled={busy || switching || offline}
    >
      Switch account
    </Button>
  );
  return (
    <AccountFocused
      title="This setup link is for another address"
      titleSize="section"
      actionLayout="stack"
      description={
        <FocusedPageLead
          lines={[
            ...(email
              ? [
                  <>
                    You’re signed in as <EmailAddress address={email} />.
                  </>,
                ]
              : []),
            ...(controls
              ? ["Send a confirm link to the address this setup link names."]
              : notice
                ? []
                : ["Email is unavailable on this server."]),
          ]}
        />
      }
      primaryAction={
        controls ? (
          <Button
            form={confirmForm}
            type="submit"
            size="lg"
            variant="primary"
            loading={busy}
            loadingLabel="Sending the link…"
            disabled={switching || offline}
          >
            Send a confirm link
          </Button>
        ) : (
          switchButton
        )
      }
      secondaryAction={controls && switchButton}
    >
      {controls && <ConfirmForm id={confirmForm} controls={controls} />}
      <ConfirmForm id={switchForm} controls={switchAccount} />
      <AccountAlert notice={notice} offline={offline} ref={noticeRef} />
    </AccountFocused>
  );
}

function ConfirmSent({
  controls,
  status,
  notice,
  offline,
  switchAccount,
  switching,
}: Extract<SetupLinkViewProps, { state: "confirm_sent" }>) {
  const resendForm = useId();
  const switchForm = useId();
  return (
    <EmailSentView
      title="Check your email"
      resend={
        offline
          ? undefined
          : {
              form: resendForm,
              status,
              disabled: switching,
              onResend: () => {},
            }
      }
      notice={notice}
      before={
        <>
          <ConfirmForm id={resendForm} controls={controls} />
          <ConfirmForm id={switchForm} controls={switchAccount} />
          <AccountAlert offline={offline} />
        </>
      }
      after={
        <p>
          <AccountLink
            form={switchForm}
            disabled={status === "sending" || switching || offline}
          >
            Switch account
          </AccountLink>
        </p>
      }
    >
      <FocusedPageLead>
        If the link is still available, a confirm link is on its way.
      </FocusedPageLead>
    </EmailSentView>
  );
}

function ConfirmForm({
  id,
  controls,
}: {
  id: string;
  controls: AccountFormControls;
}) {
  return (
    <form hidden id={id} action={controls.action} onSubmit={controls.onSubmit}>
      {controls.hidden}
    </form>
  );
}

const refusalTitles = {
  ended: "This setup link has ended",
  not_offered: "Setup links are unavailable",
  personal_namespace: "This namespace can’t be joined",
};

export function SetupLinkView(props: SetupLinkViewProps) {
  switch (props.state) {
    case "offer":
      return <JoinOffer {...props} />;
    case "another_address":
      return <AnotherAddress {...props} />;
    case "confirm_sent":
      return <ConfirmSent {...props} />;
    case "already_in":
      return (
        <AccountFocused
          title={props.message}
          trust={<Seal pose="welcome" size="moment" />}
          actionLayout="stack"
          primaryAction={
            <Button
              size="lg"
              variant="primary"
              render={<a href={props.href} />}
            >
              Open {props.organization}
            </Button>
          }
        />
      );
    case "ended":
    case "not_offered":
    case "personal_namespace":
      return (
        <AccountFocused
          title={refusalTitles[props.state]}
          titleSize="section"
          actionLayout="stack"
          description={
            props.sentence && (
              <FocusedPageLead>{props.sentence}</FocusedPageLead>
            )
          }
          primaryAction={
            props.signInHref && (
              <Button
                size="lg"
                variant="primary"
                render={<a href={props.signInHref} />}
              >
                Sign in
              </Button>
            )
          }
        />
      );
    case "loading":
      return (
        <FocusedPageLoading label="Loading the setup link…" shape="moment" />
      );
  }
}
