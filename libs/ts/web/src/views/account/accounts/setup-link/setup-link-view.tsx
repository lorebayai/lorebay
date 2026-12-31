import { Button } from "@lorebay/ui/button";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import {
  FocusedPageFacts,
  FocusedPageLead,
  FocusedPageLoading,
} from "@lorebay/ui/focused-page";
import { useFormats } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import { personInitials } from "@lorebay/ui/person-initials";
import { Seal } from "@lorebay/ui/seal";
import { Tile } from "@lorebay/ui/tile";
import { useTranslations } from "#translator";
import { ChevronDown } from "lucide-react";
import { useId, type ReactNode, type Ref } from "react";

import type { SpaceMemberRole } from "../../../../api/space-members";
import type { WebMessageKey } from "../../../../../messages";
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

const roleLabelKeys = {
  admin: "web.account.setupLink.roles.admin",
  member: "web.account.setupLink.roles.member",
  owner: "web.account.setupLink.roles.owner",
  contributor: "web.account.setupLink.roles.contributor",
  viewer: "web.account.setupLink.roles.viewer",
} as const satisfies Record<string, WebMessageKey>;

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
      reviewOpenSpaces?: boolean;
      openSpacesRef?: Ref<HTMLDetailsElement>;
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
  | {
      state: "joined";
      organization: string;
      href: string;
      skippedSpaces: readonly string[];
    }
  | {
      state: "already_in";
      organization: string;
      message: ReactNode;
      href: string;
      skippedSpaces?: readonly string[];
    }
  | (SetupLinkRefusal & { signInHref?: string })
  | { state: "loading" };

export type SetupLinkRefusal = {
  state: "ended" | "not_offered" | "personal_namespace";
  sentence?: string;
};

function SpaceName({ space }: { space: SetupLinkSpace }) {
  const t = useTranslations();
  return (
    <span className={styles.spaceDetails}>
      <bdi>{space.name}</bdi>
      <span className={styles.role}>{t(roleLabelKeys[space.role])}</span>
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
  reviewOpenSpaces,
  openSpacesRef,
}: Extract<SetupLinkViewProps, { state: "offer" }>) {
  const t = useTranslations();
  const formId = useId();
  const spacesTitle = useId();
  return (
    <AccountFocused
      bare
      pinPhoneActions
      trust={
        <Tile
          letter={personInitials(offer.organization, 1)}
          tone="inverse"
          size="lg"
        />
      }
      title={
        <span
          className={
            offer.organization.length >= 40 ? styles.longTitle : undefined
          }
        >
          {t.rich("web.account.setupLink.joinTitle", {
            org: () => <bdi>{offer.organization}</bdi>,
          })}
        </span>
      }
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
          loadingLabel={t(
            refresh
              ? "web.account.setupLink.checking"
              : "web.account.setupLink.joining",
          )}
          disabled={offline}
        >
          {t(
            refresh
              ? "web.account.setupLink.checkAgain"
              : "web.account.setupLink.accept",
          )}
        </Button>
      }
    >
      <form
        noValidate
        className={styles.offer}
        id={formId}
        action={controls.action}
        onSubmit={controls.onSubmit}
      >
        {controls.hidden}
        <AccountAlert notice={notice} offline={offline} ref={noticeRef} />
        <FocusedPageFacts
          variant="rows"
          rows={[
            [
              t("web.account.setupLink.role"),
              t(
                offer.role === "admin"
                  ? "web.account.setupLink.offerRoles.admin"
                  : "web.account.setupLink.offerRoles.member",
              ),
            ],
            ...(offer.email
              ? ([
                  [
                    t("web.account.setupLink.signedInAs"),
                    <EmailAddress address={offer.email} />,
                  ],
                ] as const)
              : []),
            [t("web.account.setupLink.expires"), offer.expires],
          ]}
        />
        {offer.spaces && offer.spaces.length > 0 && (
          <section className={styles.spaces} aria-labelledby={spacesTitle}>
            <h2 id={spacesTitle}>
              {t("web.account.setupLink.includedSpaces")}
            </h2>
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
          <details
            className={styles.openSpaces}
            open={reviewOpenSpaces || undefined}
            ref={openSpacesRef}
          >
            <summary>
              {t("web.account.setupLink.openSpacesCount", {
                count: offer.openSpaces.length,
              })}
              <Icon icon={ChevronDown} />
            </summary>
            <fieldset
              aria-label={t("web.account.setupLink.openSpaces")}
              className={styles.spaces}
              disabled={busy || offline}
            >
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
          </details>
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
  const t = useTranslations();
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
      {t("web.account.setupLink.switchAccount")}
    </Button>
  );
  return (
    <AccountFocused
      title={t("web.account.setupLink.anotherAddressTitle")}
      titleSize="section"
      actionLayout="stack"
      description={
        <FocusedPageLead
          lines={[
            ...(email
              ? [
                  t.rich("web.account.setupLink.anotherAddressSignedIn", {
                    address: () => <EmailAddress address={email} />,
                  }),
                ]
              : []),
            ...(controls
              ? [t("web.account.setupLink.anotherAddressSend")]
              : notice
                ? []
                : [t("web.account.setupLink.emailUnavailable")]),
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
            loadingLabel={t("web.account.setupLink.sendingLink")}
            disabled={switching || offline}
          >
            {t("web.account.setupLink.sendConfirmLink")}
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
  const t = useTranslations();
  const resendForm = useId();
  const switchForm = useId();
  return (
    <EmailSentView
      title={t("web.account.emailLink.checkYourEmail")}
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
            {t("web.account.setupLink.switchAccount")}
          </AccountLink>
        </p>
      }
    >
      <FocusedPageLead>
        {t("web.account.setupLink.confirmSentLead")}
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

const refusalTitleKeys = {
  ended: "web.account.setupLink.refusalEnded",
  not_offered: "web.account.setupLink.refusalNotOffered",
  personal_namespace: "web.account.setupLink.refusalPersonalNamespace",
} as const satisfies Record<SetupLinkRefusal["state"], WebMessageKey>;

export function SetupLinkView(props: SetupLinkViewProps) {
  const t = useTranslations();
  const format = useFormats();
  switch (props.state) {
    case "offer":
      return <JoinOffer {...props} />;
    case "another_address":
      return <AnotherAddress {...props} />;
    case "confirm_sent":
      return <ConfirmSent {...props} />;
    case "already_in":
    case "joined":
      return (
        <AccountFocused
          title={
            props.state === "joined"
              ? t.rich("web.account.setupLink.joined", {
                  org: () => <bdi>{props.organization}</bdi>,
                })
              : props.message
          }
          description={
            props.skippedSpaces?.length ? (
              <FocusedPageLead>
                {t("web.account.setupLink.skippedSpaces", {
                  spaces: format.list(
                    props.skippedSpaces.map((name) => `\u2068${name}\u2069`),
                    "and",
                  ),
                })}
              </FocusedPageLead>
            ) : undefined
          }
          trust={<Seal pose="welcome" size="moment" />}
          actionLayout="stack"
          primaryAction={
            <Button
              size="lg"
              variant="primary"
              render={<a href={props.href} />}
            >
              {t.rich("web.account.setupLink.openOrg", {
                org: () => <bdi>{props.organization}</bdi>,
              })}
            </Button>
          }
        />
      );
    case "ended":
    case "not_offered":
    case "personal_namespace":
      return (
        <AccountFocused
          align="center"
          trust={<Seal pose="not-found" size="moment" />}
          title={t(refusalTitleKeys[props.state])}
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
                {t("web.account.setupLink.signIn")}
              </Button>
            )
          }
        />
      );
    case "loading":
      return (
        <FocusedPageLoading
          label={t("web.account.setupLink.loading")}
          shape="moment"
        />
      );
  }
}
