"use client";

import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import {
  FocusedPage,
  FocusedPageFacts,
  FocusedPageLead,
  FocusedPageLoading,
  FocusedPageParties,
  FocusedPagePermissions,
} from "@lorebay/ui/focused-page";
import {
  HarnessLogo,
  harnessNamedBy,
  resolveHarness,
} from "@lorebay/ui/harness-logo";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { Logo } from "@lorebay/ui/logo";
import { Notice } from "@lorebay/ui/notice";
import {
  NativeRadioGroup,
  RadioGroup,
  RadioOption,
} from "@lorebay/ui/radio-group";
import { Seal } from "@lorebay/ui/seal";
import { NativeSelect } from "@lorebay/ui/select";
import { Tile, type TileProps } from "@lorebay/ui/tile";
import { BookOpen, Layers, Plug, ShieldCheck } from "lucide-react";
import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import {
  useId,
  useState,
  type SubmitEventHandler,
  type ReactNode,
} from "react";
import { consentRefusalKeys } from "../../../tables/consent";
import { OrgPick, type OrgOption } from "./org-pick";
import styles from "./consent-view.module.css";

export type ConsentTool = {
  name: string;
  mark?: string;
  verified: boolean;
  returnsTo?: { kind: "web"; domain: string } | { kind: "computer" };
  terms?: { vendor: string; href: string };
  /** The host of the document the app describes itself in. */
  documentHost?: string;
};

export type ConsentRefusalCause =
  | "address"
  | "client_id_mismatch"
  | "invalid_document"
  | "limited"
  | "redirect_uri_not_listed"
  | "response"
  | "too_large"
  | "unreachable";

type ConsentParty = {
  name: string;
  initial: string;
  tone: NonNullable<TileProps["tone"]>;
};

type ConsentAgent = ConsentParty & { harness?: string };

export type ConsentRequest =
  | { kind: "connect"; person: string }
  | {
      kind: "add-tool";
      person: string;
      agent: ConsentAgent;
      connectedTool?: string;
      asked?: string;
    }
  | {
      kind: "add-agent";
      person: string;
      agent: ConsentAgent;
      connectedAgent: string;
      asked?: string;
    };

export type ConsentPostDestination = "private" | "shared";

type PostChoice =
  | {
      kind: "choose";
      value: ConsentPostDestination;
      onChange: (value: ConsentPostDestination) => void;
    }
  | { kind: "declared"; value: ConsentPostDestination };

type ConsentPrompt = {
  state: "prompt";
  tool: ConsentTool;
  org?: ConsentParty;
  namespacePick?: {
    options: readonly OrgOption[];
    value: string;
    onChange: (id: string) => void;
    /** Posts the choice for its permissions, where the page can't show them itself. */
    review?: boolean;
  };
  request: ConsentRequest;
  readOnly?: boolean;
  defaultDetailsOpen?: boolean;
  busy?: boolean;
  offline?: boolean;
  refusal?: string;
  posting?: PostChoice;
  /** Whether the server offers My agents, where a tool is disconnected. */
  myAgents: boolean;
  onConfirm: (destination: ConsentPostDestination) => void;
  onCancel: () => void;
  form?: {
    id: string;
    action: (formData: FormData) => void;
    onSubmit: SubmitEventHandler<HTMLFormElement>;
    fields: ReactNode;
    /** Offers the choices as form controls until the page's script runs. */
    native?: boolean;
  };
};

export type ConsentViewProps =
  | ConsentPrompt
  | {
      state: "connected" | "canceled";
      tool: string;
      request: ConsentRequest;
      /** The namespace's name, where the page still knows it. */
      org?: string;
      continueHref?: string;
    }
  | {
      state: "wrong_account";
      /** The server's sentence, which names the signed-in account. */
      message: string;
      action: (form: FormData) => void | Promise<void>;
    }
  | {
      state: "refused";
      cause: ConsentRefusalCause;
      host?: string;
      retryMinutes?: number;
    }
  | { state: "loading" | "lapsed" };

const isolate = (value: string) => `\u2068${value}\u2069`;

function confirmLabel(t: Translate, request: ConsentRequest, tool: string) {
  if (request.kind === "add-tool")
    return t.rich("web.account.consent.prompt.continueAs", {
      agent: () => <bdi>{request.agent.name}</bdi>,
    });
  return request.kind === "add-agent"
    ? t("web.account.consent.prompt.add")
    : t.rich("web.account.consent.prompt.connect", {
        tool: () => <bdi>{tool}</bdi>,
      });
}

function tileParty({ name, initial, tone }: ConsentParty) {
  return { name, mark: <Tile letter={initial} tone={tone} size="lg" /> };
}

function ConsentHeading({
  request,
  tool,
  org,
}: {
  request: ConsentRequest;
  tool: string;
  org?: string;
}) {
  const t = useTranslations();
  if (request.kind === "add-tool")
    return t.rich("web.account.consent.prompt.continueHeading", {
      agent: () => <bdi>{request.agent.name}</bdi>,
    });
  if (request.kind === "add-agent")
    return t.rich("web.account.consent.prompt.addAgentHeading", {
      agent: () => <bdi>{request.agent.name}</bdi>,
      tool: () => <bdi>{tool}</bdi>,
    });
  return org
    ? t.rich("web.account.consent.prompt.connectHeadingIn", {
        tool: () => <bdi>{tool}</bdi>,
        person: () => (
          <span className={styles.person}>
            <bdi>{request.person}</bdi>
          </span>
        ),
        org: () => <bdi>{org}</bdi>,
      })
    : t.rich("web.account.consent.prompt.connectHeading", {
        tool: () => <bdi>{tool}</bdi>,
        person: () => (
          <span className={styles.person}>
            <bdi>{request.person}</bdi>
          </span>
        ),
      });
}

function ConsentParties({
  request,
  tool,
  org,
}: {
  request: ConsentRequest;
  tool: ConsentTool;
  org: ConsentParty;
}) {
  const t = useTranslations();
  const toolParty = {
    name: tool.verified
      ? tool.name
      : t("web.account.consent.prompt.unverifiedName", {
          tool: isolate(tool.name),
        }),
    markLabel: tool.verified
      ? t("web.account.consent.prompt.verified", { tool: isolate(tool.name) })
      : undefined,
    mark:
      tool.verified && tool.mark ? (
        <HarnessLogo
          harness={tool.mark}
          namedBy={tool.name}
          variant="brand"
          presentation="nested"
        />
      ) : (
        <Icon icon={Plug} size="md" />
      ),
  };
  if (request.kind === "connect")
    return <FocusedPageParties from={toolParty} to={tileParty(org)} />;
  const { harness } = request.agent;
  const agent = {
    ...tileParty(request.agent),
    // A party's mark is hidden from screen readers unless it is named.
    markLabel:
      harness && !harnessNamedBy(request.agent.name, harness)
        ? resolveHarness(harness).name
        : undefined,
    supplement: harness && (
      <HarnessLogo
        harness={harness}
        namedBy={request.agent.name}
        variant="brand"
        presentation="nested"
      />
    ),
  };
  return request.kind === "add-agent" ? (
    <FocusedPageParties from={agent} to={toolParty} direction="forward" />
  ) : (
    <FocusedPageParties from={toolParty} to={agent} direction="forward" />
  );
}

function ToolWarning({
  tool,
  request,
}: {
  tool: ConsentTool;
  request: ConsentRequest;
}) {
  const t = useTranslations();
  const webReturn = tool.returnsTo?.kind === "web";
  if (request.kind === "connect" && tool.verified && webReturn) return null;
  return (
    <Notice variant="tinted" tone="warning">
      {t("web.account.consent.prompt.startedIt")}
    </Notice>
  );
}

function SignInSource({
  tool,
  request,
}: {
  tool: ConsentTool;
  request: ConsentRequest;
}) {
  const t = useTranslations();
  const { documentHost, returnsTo } = tool;
  if (!documentHost && !returnsTo) return null;
  // Only a first connection is opened by the tool; a later one opens from a link, on any device.
  const opened = request.kind === "connect";
  const goes =
    returnsTo?.kind === "web"
      ? t.rich(
          opened
            ? "web.account.consent.prompt.signInReturnsTo"
            : "web.account.consent.prompt.signInWentTo",
          {
            domain: () => <bdi dir="ltr">{returnsTo.domain}</bdi>,
          },
        )
      : returnsTo &&
        t(
          opened
            ? "web.account.consent.prompt.signInReturnsHere"
            : "web.account.consent.prompt.signInWentToProgram",
        );
  return (
    <FocusedPageLead
      variant="aside"
      className={styles.breakable}
      lines={[
        documentHost &&
          t.rich("web.account.consent.prompt.detailsFrom", {
            host: () => <bdi dir="ltr">{documentHost}</bdi>,
          }),
        goes,
      ]}
    />
  );
}

function TermsLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <Link variant="inline" href={href} target="_blank" rel="noreferrer">
      {children}&nbsp;<span aria-hidden="true">›</span>
    </Link>
  );
}

function PostingOptions({
  posting,
  busy,
  nativeForm,
}: {
  posting: PostChoice;
  busy?: boolean;
  nativeForm?: string;
}) {
  const t = useTranslations();
  const label = useId();
  const onlyYou = posting.value === "private";
  // Set once and kept, so a later pick never closes the fold under the person.
  const [open, setOpen] = useState(!onlyYou);
  if (!onlyYou && !open) setOpen(true);
  function pick(value: string | null) {
    if (
      posting.kind === "choose" &&
      (value === "private" || value === "shared")
    )
      posting.onChange(value);
  }
  const destinations = [
    { value: "private", label: t("web.account.consent.prompt.private") },
    { value: "shared", label: t("web.account.consent.prompt.shared") },
  ] as const;
  // A tool that declares private posting can't post in shared channels, so there is nothing to ask.
  if (posting.kind === "declared" && onlyYou) return null;
  const options =
    nativeForm && posting.kind === "choose" ? (
      <NativeRadioGroup
        aria-labelledby={label}
        name="posting"
        form={nativeForm}
        options={destinations}
        defaultValue={posting.value}
        disabled={busy}
        onPicked={pick}
      />
    ) : (
      <RadioGroup
        aria-labelledby={label}
        value={posting.value}
        required={posting.kind === "choose"}
        readOnly={busy || posting.kind === "declared"}
        onValueChange={pick}
      >
        {destinations.map(({ value, label: text }) => (
          <RadioOption key={value} value={value} label={text} />
        ))}
      </RadioGroup>
    );
  if (posting.kind === "declared")
    return (
      <section aria-labelledby={label}>
        <FocusedPageLead variant="aside">
          <span id={label}>{t("web.account.consent.prompt.wherePosts")}</span>
        </FocusedPageLead>
        {options}
      </section>
    );
  // Without script the pick changes under the line, so both of its texts are there for CSS.
  const eitherAnswer = onlyYou || nativeForm !== undefined;
  return (
    <details className={styles.posting} open={open || undefined}>
      {/* Folded, a shared answer would leave the question with no answer in sight. */}
      <summary
        tabIndex={onlyYou ? undefined : -1}
        onClick={
          onlyYou
            ? undefined
            : (event) => {
                event.preventDefault();
              }
        }
      >
        {eitherAnswer && (
          <span className={styles.onlyYou}>
            {t("web.account.consent.prompt.onlyYou")}{" "}
            <span className={styles.change}>
              {t("web.account.consent.prompt.changePosting")}
            </span>
          </span>
        )}
        <span id={label} className={eitherAnswer ? styles.question : undefined}>
          {t("web.account.consent.prompt.wherePosts")}
        </span>
      </summary>
      {options}
    </details>
  );
}

function NamespaceReview({
  pick,
  form,
  disabled,
}: {
  pick: NonNullable<ConsentPrompt["namespacePick"]>;
  form: NonNullable<ConsentPrompt["form"]>;
  disabled?: boolean;
}) {
  const t = useTranslations();
  const id = useId();
  return (
    <form
      action={form.action}
      onSubmit={form.onSubmit}
      className={styles.review}
      noValidate
    >
      <input type="hidden" name="intent" value="review_namespace" />
      <label htmlFor={id}>{t("web.account.consent.prompt.namespace")}</label>
      <NativeSelect
        id={id}
        name="namespace"
        defaultValue={pick.value}
        onPicked={pick.onChange}
        disabled={disabled}
        required
      >
        <option value="">
          {t("web.account.consent.prompt.chooseNamespace")}
        </option>
        {pick.options.map((option) => (
          <option key={option.id} value={option.id}>
            {isolate(option.name)}
          </option>
        ))}
      </NativeSelect>
      <Button type="submit" size="lg" disabled={disabled} focusableWhenDisabled>
        {t("web.account.consent.prompt.review")}
      </Button>
    </form>
  );
}

function Permissions({
  tool,
  org,
  person,
  readOnly,
  destination,
  native,
  defaultDetailsOpen,
  children,
}: {
  tool: ConsentTool;
  org: string;
  person?: string;
  readOnly?: boolean;
  destination: ConsentPostDestination;
  /** The answer can change without script. */
  native: boolean;
  defaultDetailsOpen?: boolean;
  /** The posting question, under the three rows. */
  children?: ReactNode;
}) {
  const t = useTranslations();
  const brand = t("brand");
  // A pick without script can't redraw the page, so CSS shows the checked answer's words.
  const byAnswer = (say: (shared: boolean) => ReactNode) =>
    native ? (
      <>
        <span className={styles.ifPrivate}>{say(false)}</span>
        <span className={styles.ifShared}>{say(true)}</span>
      </>
    ) : (
      say(destination === "shared")
    );
  const work = (shared: boolean) => {
    if (readOnly)
      return t.rich(
        shared
          ? "web.account.consent.prompt.readsOnlyShared"
          : "web.account.consent.prompt.readsOnlyPrivate",
        { org: () => <bdi>{org}</bdi>, brand },
      );
    return t(
      shared
        ? "web.account.consent.prompt.canWorkShared"
        : "web.account.consent.prompt.canWorkPrivate",
      { brand },
    );
  };
  const receives = (shared: boolean) => {
    const personal = String(!shared);
    if (tool.terms) {
      const { href, vendor } = tool.terms;
      return t.rich("web.account.consent.prompt.receivesTerms", {
        tool: () => <bdi>{tool.name}</bdi>,
        personal,
        vendor,
        terms: (chunks) => <TermsLink href={href}>{chunks}</TermsLink>,
      });
    }
    return (
      <>
        {t.rich("web.account.consent.prompt.receives", {
          tool: () => <bdi>{tool.name}</bdi>,
          personal,
        })}{" "}
        {t("web.account.consent.prompt.unknownTerms", { brand })}
      </>
    );
  };
  const detailCan = (shared: boolean) =>
    readOnly
      ? t.rich(
          shared
            ? "web.account.consent.prompt.detailReadShared"
            : "web.account.consent.prompt.detailReadPrivate",
          { org: () => <bdi>{org}</bdi>, brand },
        )
      : t(
          shared
            ? "web.account.consent.prompt.detailWorkShared"
            : "web.account.consent.prompt.detailWorkPrivate",
          { brand },
        );
  const detailReceives = (shared: boolean) => {
    const personal = String(!shared);
    const body = tool.terms
      ? (() => {
          const { href, vendor } = tool.terms;
          return t.rich("web.account.consent.prompt.receivesDetailTerms", {
            personal,
            vendor,
            terms: (chunks) => <TermsLink href={href}>{chunks}</TermsLink>,
          });
        })()
      : t("web.account.consent.prompt.receivesDetail", { personal });
    return (
      <>
        {body}{" "}
        {t.rich("web.account.consent.prompt.retention", {
          brand,
          tool: () => <bdi>{tool.name}</bdi>,
        })}
      </>
    );
  };

  return (
    <div className={styles.answers}>
      <FocusedPagePermissions
        rows={[
          {
            id: "org",
            icon: ShieldCheck,
            content: t.rich("web.account.consent.prompt.worksOnly", {
              org: () => <bdi>{org}</bdi>,
            }),
          },
          { id: "work", icon: Layers, content: byAnswer(work) },
          { id: "terms", icon: BookOpen, content: byAnswer(receives) },
        ]}
      />
      {children}
      <Disclosure defaultOpen={defaultDetailsOpen}>
        <DisclosureTrigger variant="inline">
          {t("web.account.consent.prompt.detail")}
        </DisclosureTrigger>
        <DisclosurePanel>
          <FocusedPageFacts
            rows={[
              ...(person
                ? ([[t("web.account.consent.prompt.actsFor"), person]] as const)
                : []),
              [
                t("web.account.consent.prompt.worksIn"),
                t.rich("web.account.consent.prompt.only", {
                  org: () => <bdi>{org}</bdi>,
                }),
              ],
              [
                t("web.account.consent.prompt.posts"),
                byAnswer((shared) =>
                  t(
                    shared
                      ? "web.account.consent.prompt.postsShared"
                      : "web.account.consent.prompt.postsPrivate",
                  ),
                ),
              ],
              [t("web.account.consent.prompt.can"), byAnswer(detailCan)],
              [
                t("web.account.consent.prompt.receivesLabel"),
                byAnswer(detailReceives),
              ],
            ]}
          />
        </DisclosurePanel>
      </Disclosure>
    </div>
  );
}

function Prompt({
  tool,
  org,
  namespacePick,
  request,
  posting,
  myAgents,
  readOnly,
  defaultDetailsOpen,
  busy,
  offline,
  refusal,
  onConfirm,
  onCancel,
  form,
}: ConsentPrompt) {
  const t = useTranslations();
  const format = useFormats();
  const connect = request.kind === "connect";
  const already =
    request.kind === "add-agent"
      ? t("web.account.consent.prompt.alreadyHere", {
          agent: isolate(request.connectedAgent),
        })
      : request.kind === "add-tool" &&
        request.connectedTool &&
        t("web.account.consent.prompt.alreadyOn", {
          tool: isolate(request.connectedTool),
        });
  const alreadyFacts =
    request.kind !== "connect" && already
      ? [
          already,
          ...(request.asked
            ? [
                t("web.account.consent.prompt.asked", {
                  when: isolate(request.asked),
                }),
              ]
            : []),
        ]
      : [];
  const destination = posting?.value ?? "private";
  const nativeForm =
    form?.native && posting?.kind === "choose" ? form.id : undefined;
  const disconnect = t(
    !myAgents
      ? "web.account.consent.prompt.disconnectByAgent"
      : connect
        ? "web.account.consent.prompt.disconnect"
        : "web.account.consent.prompt.disconnectOne",
  );
  return (
    <FocusedPage
      fullScreen
      titleSize="section"
      brand={<Logo />}
      trust={org && <ConsentParties tool={tool} org={org} request={request} />}
      title={
        <h1 tabIndex={-1}>
          <ConsentHeading tool={tool.name} org={org?.name} request={request} />
        </h1>
      }
      primaryAction={
        <Button
          className={styles.confirm}
          variant="primary"
          size="lg"
          disabled={!org || offline}
          type={form ? "submit" : "button"}
          form={form?.id}
          name={form ? "decision" : undefined}
          value={form ? "connect" : undefined}
          loading={busy}
          loadingLabel={t(
            request.kind === "add-agent"
              ? "web.account.consent.prompt.adding"
              : "web.account.consent.prompt.connecting",
          )}
          onClick={
            form
              ? undefined
              : () => {
                  if (org && !offline && !busy) onConfirm(destination);
                }
          }
        >
          {confirmLabel(t, request, tool.name)}
        </Button>
      }
      secondaryAction={
        <Button
          size="lg"
          disabled={busy}
          type={form ? "submit" : "button"}
          form={form?.id}
          name={form ? "decision" : undefined}
          value={form ? "cancel" : undefined}
          onClick={form ? undefined : onCancel}
        >
          {t("web.account.consent.prompt.cancel")}
        </Button>
      }
    >
      {form && (
        <form
          id={form.id}
          action={form.action}
          onSubmit={form.onSubmit}
          className={styles.fields}
        >
          {form.fields}
        </form>
      )}
      <ToolWarning tool={tool} request={request} />
      {request.kind === "add-tool" && org && (
        <FocusedPageLead className={styles.breakable}>
          {t.rich("web.account.consent.prompt.keeps", {
            agent: () => <bdi>{request.agent.name}</bdi>,
            org: () => <bdi>{org.name}</bdi>,
          })}
        </FocusedPageLead>
      )}
      {namespacePick &&
        (namespacePick.review && form ? (
          <NamespaceReview
            pick={namespacePick}
            form={form}
            disabled={busy || offline}
          />
        ) : (
          <OrgPick
            options={namespacePick.options}
            value={namespacePick.value}
            onChange={namespacePick.onChange}
            label={t("web.account.consent.prompt.namespace")}
            disabled={busy || offline}
          />
        ))}
      <SignInSource tool={tool} request={request} />
      {offline && (
        <Notice variant="tinted" tone="warning" role="alert">
          {t("web.account.consent.prompt.offline")}
        </Notice>
      )}
      {refusal && (
        <Notice variant="tinted" tone="warning" role="alert">
          {refusal}
        </Notice>
      )}
      {alreadyFacts.length > 0 && (
        <FocusedPageLead variant="aside">
          {format.list(alreadyFacts, "dot")}
        </FocusedPageLead>
      )}
      {org && (
        <Permissions
          tool={tool}
          org={org.name}
          person={connect ? undefined : request.person}
          readOnly={readOnly}
          destination={destination}
          native={nativeForm !== undefined}
          defaultDetailsOpen={defaultDetailsOpen}
        >
          {posting && (
            <PostingOptions
              posting={posting}
              busy={busy}
              nativeForm={nativeForm}
            />
          )}
        </Permissions>
      )}
      <FocusedPageLead variant="aside">{disconnect}</FocusedPageLead>
    </FocusedPage>
  );
}

function WrongAccount({
  message,
  action,
}: Extract<ConsentViewProps, { state: "wrong_account" }>) {
  const t = useTranslations();
  const form = useId();
  return (
    <FocusedPage
      fullScreen
      titleSize="section"
      brand={<Logo />}
      title={
        <h1 className={styles.breakable} tabIndex={-1}>
          {message}
        </h1>
      }
      primaryAction={
        <Button type="submit" form={form} variant="primary" size="lg">
          {t("web.account.consent.wrongAccount.switch")}
        </Button>
      }
    >
      <form id={form} action={action} />
    </FocusedPage>
  );
}

function outcomeTitle(
  t: Translate,
  {
    state,
    request,
    tool,
    org,
  }: Extract<ConsentViewProps, { state: "connected" | "canceled" }>,
) {
  if (state === "canceled")
    return request.kind === "connect"
      ? t.rich("web.account.consent.canceled.connect", {
          tool: () => <bdi>{tool}</bdi>,
        })
      : t("web.account.consent.canceled.add");
  if (request.kind === "add-agent")
    return t.rich("web.account.consent.connected.addAgent", {
      agent: () => <bdi>{request.agent.name}</bdi>,
    });
  return org
    ? t.rich("web.account.consent.connected.connectTo", {
        tool: () => <bdi>{tool}</bdi>,
        org: () => <bdi>{org}</bdi>,
      })
    : t.rich("web.account.consent.connected.connect", {
        tool: () => <bdi>{tool}</bdi>,
      });
}

function Stopped({
  title,
  lead,
}: {
  title: ReactNode;
  lead: readonly ReactNode[];
}) {
  return (
    <FocusedPage
      fullScreen
      titleSize="section"
      brand={<Logo />}
      title={<h1 tabIndex={-1}>{title}</h1>}
    >
      <FocusedPageLead className={styles.breakable} lines={lead} />
    </FocusedPage>
  );
}

export function ConsentView(props: ConsentViewProps) {
  const t = useTranslations();
  switch (props.state) {
    case "prompt":
      return <Prompt {...props} />;
    case "wrong_account":
      return <WrongAccount {...props} />;
    case "loading":
      return (
        <FocusedPageLoading
          label={t("web.account.consent.loading")}
          shape="consent"
        />
      );
    case "lapsed":
      return (
        <Stopped
          title={t("web.account.consent.lapsed.title")}
          lead={[
            t("web.account.consent.lapsed.leadAsk"),
            t("web.account.consent.lapsed.leadNew"),
          ]}
        />
      );
    case "refused": {
      const { cause, host, retryMinutes } = props;
      const reason =
        cause === "limited"
          ? t(consentRefusalKeys.limited, {
              brand: t("brand"),
              hasMinutes: String(retryMinutes !== undefined),
              minutes: retryMinutes ?? 0,
            })
          : t.rich(consentRefusalKeys[cause], {
              brand: t("brand"),
              hasHost: String(host !== undefined),
              host: () => <bdi dir="ltr">{host}</bdi>,
            });
      return (
        <Stopped
          title={t("web.account.consent.refused.title")}
          lead={[reason, t("web.account.consent.refused.nothing")]}
        />
      );
    }
    case "connected":
    case "canceled": {
      const success = props.state === "connected";
      return (
        <FocusedPage
          fullScreen
          titleSize={success ? "headline" : "section"}
          brand={<Logo />}
          trust={success ? <Seal pose="approved" size="moment" /> : undefined}
          title={<h1 tabIndex={-1}>{outcomeTitle(t, props)}</h1>}
          primaryAction={
            props.continueHref && (
              <Button
                variant="primary"
                size="page-action"
                render={<a href={props.continueHref} />}
              >
                {t("web.account.consent.continue")}
              </Button>
            )
          }
        >
          <FocusedPageLead>
            {t.rich(
              success
                ? "web.account.consent.connected.lead"
                : "web.account.consent.canceled.lead",
              { tool: () => <bdi>{props.tool}</bdi> },
            )}
          </FocusedPageLead>
        </FocusedPage>
      );
    }
  }
}
