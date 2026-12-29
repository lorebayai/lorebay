"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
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
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "@lorebay/ui/phone-sheet";
import { usePhonePreference } from "@lorebay/ui/popover";
import {
  NativeRadioGroup,
  RadioGroup,
  RadioOption,
} from "@lorebay/ui/radio-group";
import { Tile, type TileProps } from "@lorebay/ui/tile";
import {
  ArrowRight,
  BookOpen,
  ChevronRight,
  CircleCheck,
  Layers,
  Plug,
  ShieldCheck,
  User,
} from "lucide-react";
import {
  useContext,
  useId,
  useState,
  type ReactNode,
  type SubmitEventHandler,
} from "react";
import { reportedToolNameLabel } from "../../../shell/oauth-tool-words";
import { consentRefusalKeys } from "../../../tables/consent";
import { LanguageSlotContext } from "../../account/accounts/language-slot";
import styles from "./consent-view.module.css";

export type OrgOption = {
  id: string;
  name: string;
  letter: string;
  tone: NonNullable<TileProps["tone"]>;
  address?: string;
  description?: string;
  disabled?: boolean;
};

export type ConsentTool = {
  name: string;
  reportedName?: string;
  mark?: string;
  verified: boolean;
  strength?: "verified" | "declared" | "self_described";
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
type ConsentOrg = ConsentParty & { address?: string };

export type ConsentRequest =
  | { kind: "connect"; person: string }
  | {
      kind: "add-tool";
      person: string;
      agent: ConsentAgent;
      connectedTool?: string;
      connectedToolReportedName?: string;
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
  org?: ConsentOrg;
  changeNamespaceHref?: string;
  onChangeNamespace?: () => void;
  namespacePick?: {
    options: readonly OrgOption[];
    value: string;
    onChange: (id: string) => void;
    onContinue?: () => void;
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
  | { state: "loading" | "lapsed" | "used" | "dead" };

const isolate = (value: string) => `\u2068${value}\u2069`;

function showToolWarning(tool: ConsentTool, request: ConsentRequest) {
  return !(
    request.kind === "connect" &&
    tool.verified &&
    tool.returnsTo?.kind === "web"
  );
}

function toolCaption(t: Translate, tool: ConsentTool) {
  if (tool.verified)
    return t("web.accountAccess.consent.prompt.verifiedName", {
      tool: isolate(tool.name),
    });
  if (tool.reportedName) return tool.name;
  return t("web.accountAccess.consent.prompt.unverifiedName", {
    tool: isolate(tool.name),
  });
}

function toolStrengthLabel(t: Translate, tool: ConsentTool) {
  if (tool.verified || tool.strength === "verified")
    return t("web.accountAccess.consent.prompt.verified", {
      tool: isolate(tool.name),
    });
  if (tool.strength === "declared")
    return t("web.accountAccess.consent.prompt.strengthDeclared", {
      tool: isolate(tool.name),
    });
  return t("web.accountAccess.consent.prompt.strengthSelfDescribed", {
    tool: isolate(tool.name),
  });
}

function signInSourceLines(
  t: Translate,
  tool: ConsentTool,
  request: ConsentRequest,
) {
  const { documentHost, returnsTo } = tool;
  const opened = request.kind === "connect";
  const documentLine = documentHost
    ? t.rich("web.accountAccess.consent.prompt.detailsFrom", {
        host: () => <bdi dir="ltr">{documentHost}</bdi>,
      })
    : undefined;
  const returnLine =
    returnsTo?.kind === "web"
      ? t.rich(
          opened
            ? "web.accountAccess.consent.prompt.signInReturnsTo"
            : "web.accountAccess.consent.prompt.signInWentTo",
          { domain: () => <bdi dir="ltr">{returnsTo.domain}</bdi> },
        )
      : returnsTo
        ? t(
            opened
              ? "web.accountAccess.consent.prompt.signInReturnsHere"
              : "web.accountAccess.consent.prompt.signInWentToProgram",
          )
        : undefined;
  return { documentLine, returnLine };
}

function confirmLabel(t: Translate, request: ConsentRequest, tool: string) {
  if (request.kind === "add-tool")
    return t.rich("web.accountAccess.consent.prompt.continueAs", {
      agent: () => <bdi>{request.agent.name}</bdi>,
    });
  return request.kind === "add-agent"
    ? t("web.accountAccess.consent.prompt.add")
    : t.rich("web.accountAccess.consent.prompt.connect", {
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
    return t.rich("web.accountAccess.consent.prompt.continueHeading", {
      agent: () => <bdi>{request.agent.name}</bdi>,
    });
  if (request.kind === "add-agent")
    return t.rich("web.accountAccess.consent.prompt.addAgentHeading", {
      agent: () => <bdi>{request.agent.name}</bdi>,
      tool: () => <bdi>{tool}</bdi>,
    });
  return org
    ? t.rich("web.accountAccess.consent.prompt.connectHeadingIn", {
        tool: () => <bdi>{tool}</bdi>,
        org: () => <bdi>{org}</bdi>,
      })
    : t.rich("web.accountAccess.consent.prompt.connectHeading", {
        tool: () => <bdi>{tool}</bdi>,
      });
}

function ConsentParties({
  request,
  tool,
  org,
}: {
  request: ConsentRequest;
  tool: ConsentTool;
  org?: ConsentParty;
}) {
  const t = useTranslations();
  const caption = toolCaption(t, tool);
  const toolParty = {
    name: caption,
    markLabel: tool.verified
      ? t("web.accountAccess.consent.prompt.verified", {
          tool: isolate(tool.name),
        })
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
  if (!org)
    return (
      <FocusedPageParties
        from={toolParty}
        showNames={false}
        caption={caption}
      />
    );
  if (request.kind === "connect")
    return (
      <FocusedPageParties
        from={toolParty}
        to={tileParty(org)}
        showNames={false}
        caption={caption}
      />
    );
  const { harness } = request.agent;
  const agent = {
    ...tileParty(request.agent),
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
    <FocusedPageParties
      from={agent}
      to={toolParty}
      direction="forward"
      showNames={false}
      caption={caption}
    />
  ) : (
    <FocusedPageParties
      from={toolParty}
      to={agent}
      direction="forward"
      showNames={false}
      caption={caption}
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

function SourceContent({
  documentLine,
  returnLine,
}: {
  documentLine?: ReactNode;
  returnLine?: ReactNode;
}) {
  return (
    <span className={styles.breakable}>
      {documentLine}
      {documentLine && returnLine ? " " : null}
      {returnLine}
    </span>
  );
}

function WarningBand({
  tool,
  request,
}: {
  tool: ConsentTool;
  request: ConsentRequest;
}) {
  const t = useTranslations();
  const { documentLine, returnLine } = signInSourceLines(t, tool, request);
  return (
    <Notice variant="tinted" tone="warning">
      <span className={styles.warningBody}>
        <strong>{t("web.accountAccess.consent.prompt.startedIt")}</strong>
        {documentLine && (
          <span className={styles.warningLine}>{documentLine}</span>
        )}
        {returnLine && <span className={styles.warningLine}>{returnLine}</span>}
      </span>
    </Notice>
  );
}

function OrgChoice({
  pick,
  formId,
  native,
  disabled,
}: {
  pick: NonNullable<ConsentPrompt["namespacePick"]>;
  formId?: string;
  native: boolean;
  disabled?: boolean;
}) {
  const t = useTranslations();
  const label = useId();
  const options = pick.options.map((option) => ({
    value: option.id,
    label: isolate(option.name),
    description: option.address ? (
      <bdi dir="ltr" className={styles.address}>
        {option.address}
      </bdi>
    ) : (
      option.description
    ),
    disabled: option.disabled,
  }));
  return (
    <fieldset className={styles.orgChoice} disabled={disabled}>
      <legend id={label}>
        {t("web.accountAccess.consent.prompt.namespace")}
      </legend>
      {native ? (
        <NativeRadioGroup
          aria-labelledby={label}
          name="namespace"
          form={formId}
          options={options}
          defaultValue={pick.value || undefined}
          disabled={disabled}
          onPicked={pick.onChange}
        />
      ) : (
        <RadioGroup
          aria-labelledby={label}
          value={pick.value}
          disabled={disabled}
          onValueChange={(next) => {
            if (next !== null) pick.onChange(next);
          }}
        >
          {options.map((option) => (
            <RadioOption key={option.value} {...option} />
          ))}
        </RadioGroup>
      )}
    </fieldset>
  );
}

function ChangeControl({
  href,
  onClick,
  ariaLabel,
  label,
}: {
  href?: string;
  onClick?: () => void;
  ariaLabel: string;
  label: string;
}) {
  if (href)
    return (
      <Link
        variant="inline"
        className={styles.rowLink}
        href={href}
        aria-label={ariaLabel}
      >
        {label}
      </Link>
    );
  return (
    <button
      type="button"
      className={styles.rowLink}
      aria-label={ariaLabel}
      onClick={onClick}
    >
      {label}
    </button>
  );
}

function PostingNative({
  posting,
  busy,
  nativeForm,
  label,
  destinations,
}: {
  posting: Extract<PostChoice, { kind: "choose" }>;
  busy?: boolean;
  nativeForm: string;
  label: string;
  destinations: readonly { value: ConsentPostDestination; label: string }[];
}) {
  const t = useTranslations();
  const [open, setOpen] = useState(posting.value === "shared");
  return (
    <details
      className={styles.posting}
      open={open || undefined}
      onToggle={(event) => {
        setOpen(event.currentTarget.open);
      }}
    >
      <summary className={styles.postingSummary}>
        <Icon icon={User} size="md" />
        <span className={styles.postingText}>
          <span className={styles.ifPrivate}>
            {t("web.accountAccess.consent.prompt.onlyYou")}
          </span>
          <span className={styles.ifShared}>
            {t("web.accountAccess.consent.prompt.sharedSummary")}
          </span>
        </span>
        <span
          className={styles.change}
          aria-label={t("web.accountAccess.consent.prompt.changePostingLabel")}
        >
          {t("web.accountAccess.consent.prompt.changePosting")}
        </span>
      </summary>
      <div className={styles.postingPanel}>
        <p id={label} className={styles.postingLegend}>
          {t("web.accountAccess.consent.prompt.wherePosts")}
        </p>
        <NativeRadioGroup
          aria-labelledby={label}
          name="posting"
          form={nativeForm}
          options={destinations}
          defaultValue={posting.value}
          disabled={busy}
          onPicked={(value) => {
            if (value === "private" || value === "shared")
              posting.onChange(value);
          }}
        />
      </div>
    </details>
  );
}

function buildDetailFacts({
  t,
  brand,
  tool,
  connectedToolReportedName,
  org,
  person,
  readOnly,
  byAnswer,
}: {
  t: Translate;
  brand: string;
  tool: ConsentTool;
  connectedToolReportedName?: string;
  org: string;
  person: string;
  readOnly?: boolean;
  byAnswer: (say: (shared: boolean) => ReactNode) => ReactNode;
}): readonly (readonly [string, ReactNode])[] {
  const sharedRelay = () => (
    <>
      {t("web.accountAccess.consent.prompt.sharedLinks")}{" "}
      {t("web.accountAccess.consent.prompt.openToAnswer", { brand })}
    </>
  );
  const detailCan = (shared: boolean) => {
    if (readOnly)
      return shared ? (
        <>
          {t.rich("web.accountAccess.consent.prompt.detailReadShared", {
            org: () => <bdi>{org}</bdi>,
          })}{" "}
          {sharedRelay()}
        </>
      ) : (
        t.rich("web.accountAccess.consent.prompt.detailReadPrivate", {
          org: () => <bdi>{org}</bdi>,
        })
      );
    return shared ? (
      <>
        {t("web.accountAccess.consent.prompt.detailWorkShared")} {sharedRelay()}
      </>
    ) : (
      t("web.accountAccess.consent.prompt.detailWorkPrivate")
    );
  };
  const detailReceives = (shared: boolean) => {
    const personal = String(!shared);
    const body = tool.terms
      ? (() => {
          const { href, vendor } = tool.terms;
          return t.rich(
            "web.accountAccess.consent.prompt.receivesDetailTerms",
            {
              personal,
              vendor,
              terms: (chunks) => <TermsLink href={href}>{chunks}</TermsLink>,
            },
          );
        })()
      : t("web.accountAccess.consent.prompt.receivesDetail", { personal });
    return (
      <>
        {body}{" "}
        {t.rich("web.accountAccess.consent.prompt.retention", {
          brand,
          tool: () => <bdi>{tool.name}</bdi>,
        })}
      </>
    );
  };
  return [
    [t("web.accountAccess.consent.prompt.tool"), toolStrengthLabel(t, tool)],
    ...(tool.reportedName
      ? ([
          [
            reportedToolNameLabel(t),
            <bdi key="reported-name">{tool.reportedName}</bdi>,
          ],
        ] as const)
      : []),
    ...(connectedToolReportedName
      ? ([
          [
            t("web.accountAccess.consent.prompt.connectedToolReportedName"),
            <bdi key="connected-tool-name">{connectedToolReportedName}</bdi>,
          ],
        ] as const)
      : []),
    [
      t("web.accountAccess.consent.prompt.actsFor"),
      <bdi key="person">{person}</bdi>,
    ],
    [
      t("web.accountAccess.consent.prompt.worksIn"),
      <>
        {t.rich("web.accountAccess.consent.prompt.only", {
          org: () => <bdi>{org}</bdi>,
        })}{" "}
        {t("web.accountAccess.consent.prompt.eachOrg")}
      </>,
    ],
    [
      t("web.accountAccess.consent.prompt.posts"),
      byAnswer((shared) =>
        t(
          shared
            ? "web.accountAccess.consent.prompt.postsShared"
            : "web.accountAccess.consent.prompt.postsPrivate",
        ),
      ),
    ],
    [t("web.accountAccess.consent.prompt.can"), byAnswer(detailCan)],
    [
      t("web.accountAccess.consent.prompt.receivesLabel"),
      byAnswer(detailReceives),
    ],
  ];
}

function Permissions({
  tool,
  connectedToolReportedName,
  org: { name: org },
  person,
  request,
  readOnly,
  posting,
  busy,
  nativeForm,
  changeNamespaceHref,
  onChangeNamespace,
  phone,
  defaultDetailsOpen,
}: {
  tool: ConsentTool;
  connectedToolReportedName?: string;
  org: ConsentOrg;
  person: string;
  request: ConsentRequest;
  readOnly?: boolean;
  posting?: PostChoice;
  busy?: boolean;
  nativeForm?: string;
  changeNamespaceHref?: string;
  onChangeNamespace?: () => void;
  phone: boolean;
  defaultDetailsOpen?: boolean;
}) {
  const t = useTranslations();
  const brand = t("brand");
  const postingLabel = useId();
  const [inlinePostingOpen, setInlinePostingOpen] = useState(false);
  const destination: ConsentPostDestination = posting?.value ?? "private";
  const native = nativeForm !== undefined;
  const warning = showToolWarning(tool, request);
  const { documentLine, returnLine } = signInSourceLines(t, tool, request);
  const showSourceRow =
    !warning && (documentLine != null || returnLine != null);

  const byAnswer = (say: (shared: boolean) => ReactNode) =>
    native ? (
      <>
        <span className={styles.ifPrivate}>{say(false)}</span>
        <span className={styles.ifShared}>{say(true)}</span>
      </>
    ) : (
      say(destination === "shared")
    );
  const sharedRelay = () => (
    <>
      {t("web.accountAccess.consent.prompt.sharedLinks")}{" "}
      {t("web.accountAccess.consent.prompt.openToAnswer", { brand })}
    </>
  );
  const work = (shared: boolean) => {
    if (readOnly)
      return (
        <>
          {t.rich("web.accountAccess.consent.prompt.readsOnly", {
            org: () => <bdi>{org}</bdi>,
          })}{" "}
          {shared
            ? sharedRelay()
            : t("web.accountAccess.consent.prompt.privateRelay")}
        </>
      );
    return shared ? (
      <>
        {t("web.accountAccess.consent.prompt.canWork")} {sharedRelay()}
      </>
    ) : (
      t("web.accountAccess.consent.prompt.canWorkPrivate")
    );
  };
  const receives = (shared: boolean) => {
    const personal = String(!shared);
    if (tool.terms) {
      const { href, vendor } = tool.terms;
      return t.rich("web.accountAccess.consent.prompt.receivesTerms", {
        tool: () => <bdi>{tool.name}</bdi>,
        personal,
        vendor,
        terms: (chunks) => <TermsLink href={href}>{chunks}</TermsLink>,
      });
    }
    return (
      <>
        {t.rich("web.accountAccess.consent.prompt.receives", {
          tool: () => <bdi>{tool.name}</bdi>,
          personal,
        })}{" "}
        {t("web.accountAccess.consent.prompt.unknownTerms", { brand })}
      </>
    );
  };

  const destinations = [
    {
      value: "private" as const,
      label: t("web.accountAccess.consent.prompt.private"),
    },
    {
      value: "shared" as const,
      label: t("web.accountAccess.consent.prompt.shared"),
    },
  ];
  const pickPosting = (value: string | null) => {
    if (
      posting?.kind === "choose" &&
      (value === "private" || value === "shared")
    )
      posting.onChange(value);
  };

  const hasChoosePosting = posting?.kind === "choose";
  const showDeclaredShared =
    posting?.kind === "declared" && posting.value === "shared";
  const orgAction =
    changeNamespaceHref || onChangeNamespace ? (
      <ChangeControl
        href={changeNamespaceHref}
        onClick={onChangeNamespace}
        ariaLabel={t(
          "web.accountAccess.consent.prompt.changeOrganizationLabel",
        )}
        label={t("web.accountAccess.consent.prompt.changeNamespace")}
      />
    ) : undefined;
  const postingAction =
    hasChoosePosting && !native ? (
      phone ? (
        <PhoneSheet>
          <PhoneSheetTrigger
            render={
              <button
                type="button"
                className={styles.rowLink}
                aria-label={t(
                  "web.accountAccess.consent.prompt.changePostingLabel",
                )}
              >
                {t("web.accountAccess.consent.prompt.changePosting")}
              </button>
            }
          />
          <PhoneSheetContent
            variant="question"
            title={t("web.accountAccess.consent.prompt.wherePosts")}
          >
            <RadioGroup
              aria-label={t("web.accountAccess.consent.prompt.wherePosts")}
              value={posting.value}
              required
              readOnly={busy}
              onValueChange={pickPosting}
            >
              {destinations.map(({ value, label: text }) => (
                <RadioOption key={value} value={value} label={text} />
              ))}
            </RadioGroup>
            <PhoneSheetAction variant="primary">
              {t("web.accountAccess.consent.prompt.done")}
            </PhoneSheetAction>
          </PhoneSheetContent>
        </PhoneSheet>
      ) : (
        <button
          type="button"
          className={styles.rowLink}
          aria-label={t("web.accountAccess.consent.prompt.changePostingLabel")}
          aria-expanded={inlinePostingOpen}
          onClick={() => {
            setInlinePostingOpen((open) => !open);
          }}
        >
          {t("web.accountAccess.consent.prompt.changePosting")}
        </button>
      )
    ) : undefined;

  const rows = [
    ...(showSourceRow
      ? [
          {
            id: "source",
            icon: ArrowRight,
            content: (
              <SourceContent
                documentLine={documentLine}
                returnLine={returnLine}
              />
            ),
          },
        ]
      : []),
    {
      id: "org",
      icon: ShieldCheck,
      content: t.rich("web.accountAccess.consent.prompt.worksOnly", {
        org: () => <bdi>{org}</bdi>,
      }),
      action: orgAction,
    },
    { id: "work", icon: Layers, content: byAnswer(work) },
    { id: "terms", icon: BookOpen, content: byAnswer(receives) },
    ...(hasChoosePosting && !native
      ? [
          {
            id: "posting",
            icon: User,
            content: t(
              destination === "shared"
                ? "web.accountAccess.consent.prompt.sharedSummary"
                : "web.accountAccess.consent.prompt.onlyYou",
            ),
            action: postingAction,
          },
        ]
      : []),
  ];

  const factRows = buildDetailFacts({
    t,
    brand,
    tool,
    connectedToolReportedName,
    org,
    person,
    readOnly,
    byAnswer,
  });

  return (
    <div className={styles.answers}>
      <FocusedPagePermissions divided rows={rows} />
      {hasChoosePosting && native && nativeForm && (
        <PostingNative
          posting={posting}
          busy={busy}
          nativeForm={nativeForm}
          label={postingLabel}
          destinations={destinations}
        />
      )}
      {hasChoosePosting && !native && !phone && inlinePostingOpen && (
        <section aria-labelledby={postingLabel} className={styles.postingPanel}>
          <p id={postingLabel} className={styles.postingLegend}>
            {t("web.accountAccess.consent.prompt.wherePosts")}
          </p>
          <RadioGroup
            aria-labelledby={postingLabel}
            value={posting.value}
            required
            readOnly={busy}
            onValueChange={pickPosting}
          >
            {destinations.map(({ value, label: text }) => (
              <RadioOption key={value} value={value} label={text} />
            ))}
          </RadioGroup>
        </section>
      )}
      {showDeclaredShared && (
        <section aria-labelledby={postingLabel} className={styles.postingPanel}>
          <p id={postingLabel} className={styles.postingLegend}>
            {t("web.accountAccess.consent.prompt.wherePosts")}
          </p>
          <RadioGroup
            aria-labelledby={postingLabel}
            value={posting.value}
            readOnly
          >
            {destinations.map(({ value, label: text }) => (
              <RadioOption key={value} value={value} label={text} />
            ))}
          </RadioGroup>
        </section>
      )}
      {!phone && (
        <Disclosure defaultOpen={defaultDetailsOpen}>
          <DisclosureTrigger variant="inline">
            {t("web.accountAccess.consent.prompt.detail")}
          </DisclosureTrigger>
          <DisclosurePanel>
            <FocusedPageFacts rows={factRows} />
          </DisclosurePanel>
        </Disclosure>
      )}
    </div>
  );
}

function PhoneDetailsFooter({
  tool,
  connectedToolReportedName,
  org,
  person,
  readOnly,
  destination,
  defaultOpen,
}: {
  tool: ConsentTool;
  connectedToolReportedName?: string;
  org: ConsentOrg;
  person: string;
  readOnly?: boolean;
  destination: ConsentPostDestination;
  defaultOpen?: boolean;
}) {
  const t = useTranslations();
  const brand = t("brand");
  const rows = buildDetailFacts({
    t,
    brand,
    tool,
    connectedToolReportedName,
    org: org.name,
    person,
    readOnly,
    byAnswer: (say) => say(destination === "shared"),
  });
  return (
    <PhoneSheet defaultOpen={defaultOpen}>
      <PhoneSheetTrigger
        render={
          <button type="button" className={styles.detailsRow}>
            <span>{t("web.accountAccess.consent.prompt.detail")}</span>
            <Icon icon={ChevronRight} size="sm" />
          </button>
        }
      />
      <PhoneSheetContent
        variant="question"
        size="tall"
        title={t("web.accountAccess.consent.prompt.detail")}
        detail={<FocusedPageFacts rows={rows} />}
      >
        <PhoneSheetAction variant="secondary">
          {t("web.accountAccess.consent.prompt.back")}
        </PhoneSheetAction>
      </PhoneSheetContent>
    </PhoneSheet>
  );
}

function Prompt({
  tool,
  org,
  changeNamespaceHref,
  onChangeNamespace,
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
  const isPhone = usePhonePreference() === true;
  const connect = request.kind === "connect";
  const stepOne = Boolean(namespacePick && !org);
  const native = Boolean(form?.native);
  const phoneSheet = isPhone && !native && !stepOne && Boolean(org);
  const warning = showToolWarning(tool, request);
  const { documentLine, returnLine } = signInSourceLines(t, tool, request);
  const already =
    request.kind === "add-agent"
      ? t("web.accountAccess.consent.prompt.alreadyHere", {
          agent: isolate(request.connectedAgent),
        })
      : request.kind === "add-tool" &&
        request.connectedTool &&
        t("web.accountAccess.consent.prompt.alreadyOn", {
          tool: isolate(request.connectedTool),
        });
  const alreadyFacts =
    request.kind !== "connect" && already
      ? [
          already,
          ...(request.asked
            ? [
                t("web.accountAccess.consent.prompt.asked", {
                  when: isolate(request.asked),
                }),
              ]
            : []),
        ]
      : [];
  const destination = posting?.value ?? "private";
  const nativeForm =
    native && posting?.kind === "choose" ? form?.id : undefined;
  const disconnect = t(
    !myAgents
      ? "web.accountAccess.consent.prompt.disconnectByAgent"
      : connect
        ? "web.accountAccess.consent.prompt.disconnect"
        : "web.accountAccess.consent.prompt.disconnectOne",
  );
  const selectedPickOrg = namespacePick?.options.find(
    ({ id }) => id === namespacePick.value,
  );
  return (
    <FocusedPage
      fullScreen
      className={styles.consentPage}
      pinPhoneActions={stepOne}
      titleSize="section"
      brand={<Logo size="lg" />}
      trust={<ConsentParties tool={tool} org={org} request={request} />}
      title={
        <h1 tabIndex={-1}>
          <ConsentHeading tool={tool.name} org={org?.name} request={request} />
        </h1>
      }
      description={
        <p className={styles.identity}>
          <span>
            <bdi>{request.person}</bdi>
          </span>
          {org?.address && (
            <>
              <span className={styles.identityDot} aria-hidden="true">
                {" · "}
              </span>
              <span className={styles.breakable}>
                <bdi dir="ltr">{org.address}</bdi>
              </span>
            </>
          )}
        </p>
      }
      primaryAction={
        stepOne && namespacePick ? (
          <Button
            className={styles.confirm}
            variant="primary"
            size="lg"
            disabled={(!native && !selectedPickOrg) || offline || busy}
            type={native && form ? "submit" : "button"}
            form={native && form ? form.id : undefined}
            name={native && form ? "intent" : undefined}
            value={native && form ? "review_namespace" : undefined}
            onClick={native ? undefined : () => namespacePick.onContinue?.()}
          >
            {t("web.accountAccess.consent.prompt.continueStep")}
          </Button>
        ) : (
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
                ? "web.accountAccess.consent.prompt.adding"
                : "web.accountAccess.consent.prompt.connecting",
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
        )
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
          {t("web.accountAccess.consent.prompt.cancel")}
        </Button>
      }
      footer={
        phoneSheet && org ? (
          <PhoneDetailsFooter
            tool={tool}
            connectedToolReportedName={
              request.kind === "add-tool"
                ? request.connectedToolReportedName
                : undefined
            }
            org={org}
            person={request.person}
            readOnly={readOnly}
            destination={destination}
            defaultOpen={defaultDetailsOpen}
          />
        ) : undefined
      }
    >
      {form && (
        <form
          id={form.id}
          action={form.action}
          onSubmit={form.onSubmit}
          className={styles.fields}
        >
          {/* Enter on a native radio presses the form's first submit button, which would be Cancel. */}
          {stepOne && native && (
            <button
              type="submit"
              name="intent"
              value="review_namespace"
              hidden
            />
          )}
          {form.fields}
        </form>
      )}
      {warning && <WarningBand tool={tool} request={request} />}
      {stepOne && !warning && (documentLine || returnLine) && (
        <FocusedPagePermissions
          divided
          rows={[
            {
              id: "source",
              icon: ArrowRight,
              content: (
                <SourceContent
                  documentLine={documentLine}
                  returnLine={returnLine}
                />
              ),
            },
          ]}
        />
      )}
      {request.kind === "add-tool" && org && (
        <FocusedPageLead className={styles.breakable}>
          {t.rich("web.accountAccess.consent.prompt.keeps", {
            agent: () => <bdi>{request.agent.name}</bdi>,
            org: () => <bdi>{org.name}</bdi>,
          })}
        </FocusedPageLead>
      )}
      {offline && (
        <Notice variant="tinted" tone="warning" role="alert">
          {t("web.accountAccess.consent.prompt.offline")}{" "}
          {t("web.accountAccess.consent.prompt.offlineRetry")}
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
      {stepOne && namespacePick && (
        <OrgChoice
          pick={namespacePick}
          formId={form?.id}
          native={native}
          disabled={busy || offline}
        />
      )}
      {org && (
        <Permissions
          tool={tool}
          connectedToolReportedName={
            request.kind === "add-tool"
              ? request.connectedToolReportedName
              : undefined
          }
          org={org}
          person={request.person}
          request={request}
          readOnly={readOnly}
          posting={posting}
          busy={busy}
          nativeForm={nativeForm}
          changeNamespaceHref={changeNamespaceHref}
          onChangeNamespace={onChangeNamespace}
          phone={phoneSheet}
          defaultDetailsOpen={defaultDetailsOpen}
        />
      )}
      {!stepOne && <p className={styles.disconnect}>{disconnect}</p>}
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
      brand={<Logo size="lg" />}
      title={
        <h1 className={styles.breakable} tabIndex={-1}>
          {message}
        </h1>
      }
      primaryAction={
        <Button type="submit" form={form} variant="primary" size="lg">
          {t("web.accountAccess.consent.wrongAccount.switch")}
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
      ? t.rich("web.accountAccess.consent.canceled.connect", {
          tool: () => <bdi>{tool}</bdi>,
        })
      : t("web.accountAccess.consent.canceled.add");
  if (request.kind === "add-agent")
    return t.rich("web.accountAccess.consent.connected.addAgent", {
      agent: () => <bdi>{request.agent.name}</bdi>,
    });
  return org
    ? t.rich("web.accountAccess.consent.connected.connectTo", {
        tool: () => <bdi>{tool}</bdi>,
        org: () => <bdi>{org}</bdi>,
      })
    : t.rich("web.accountAccess.consent.connected.connect", {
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
  const language = useContext(LanguageSlotContext);
  return (
    <FocusedPage
      fullScreen
      titleSize="section"
      brand={<Logo size="lg" />}
      title={<h1 tabIndex={-1}>{title}</h1>}
      footer={language ?? undefined}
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
          label={t("web.accountAccess.consent.loading")}
          shape="consent"
        />
      );
    case "lapsed":
      return (
        <Stopped
          title={t("web.accountAccess.consent.lapsed.title")}
          lead={[
            t("web.accountAccess.consent.lapsed.leadAsk"),
            t("web.accountAccess.consent.lapsed.leadNew"),
          ]}
        />
      );
    case "used":
      return (
        <Stopped
          title={t("web.accountAccess.consent.used.title")}
          lead={[
            t("web.accountAccess.consent.used.lead"),
            t("web.accountAccess.consent.closeTab"),
          ]}
        />
      );
    case "dead":
      return (
        <Stopped
          title={t("web.accountAccess.consent.dead.title")}
          lead={[t("web.accountAccess.consent.dead.lead")]}
        />
      );
    case "refused": {
      const { cause, host, retryMinutes } = props;
      const brand = t("brand");
      const reason =
        cause === "limited" ? (
          <>
            {t(consentRefusalKeys.limited, { brand })}{" "}
            {t("web.accountAccess.consent.refused.tryAgainIn", {
              hasMinutes: String(retryMinutes !== undefined),
              minutes: retryMinutes ?? 0,
            })}
          </>
        ) : (
          <>
            {t.rich(consentRefusalKeys[cause], {
              brand,
              hasHost: String(host !== undefined),
              host: () => <bdi dir="ltr">{host}</bdi>,
            })}{" "}
            {t(
              cause === "unreachable"
                ? "web.accountAccess.consent.refused.tryAgainAdmin"
                : "web.accountAccess.consent.refused.tellMaker",
            )}
          </>
        );
      return (
        <Stopped
          title={t("web.accountAccess.consent.refused.title")}
          lead={[reason, t("web.accountAccess.consent.refused.nothing")]}
        />
      );
    }
    case "connected":
      return (
        <FocusedPage
          fullScreen
          align="center"
          titleSize="headline"
          brand={<Logo size="lg" />}
          trust={
            <Icon
              icon={CircleCheck}
              className={styles.connectedMark}
              aria-hidden="true"
            />
          }
          title={<h1 tabIndex={-1}>{outcomeTitle(t, props)}</h1>}
          primaryAction={
            props.continueHref && (
              <Button
                variant="primary"
                size="page-action"
                render={<a href={props.continueHref} />}
              >
                {t("web.accountAccess.consent.continue")}
              </Button>
            )
          }
        >
          <FocusedPageLead>
            {props.request.kind === "add-agent" ? (
              <>
                {t.rich("web.accountAccess.consent.goBack", {
                  tool: () => <bdi>{props.tool}</bdi>,
                })}{" "}
                {t("web.accountAccess.consent.closeTab")}
              </>
            ) : (
              t("web.accountAccess.consent.goBackWork")
            )}
          </FocusedPageLead>
        </FocusedPage>
      );
    case "canceled":
      return (
        <FocusedPage
          fullScreen
          align="center"
          titleSize="section"
          brand={<Logo size="lg" />}
          title={<h1 tabIndex={-1}>{outcomeTitle(t, props)}</h1>}
          primaryAction={
            props.continueHref && (
              <Button
                variant="primary"
                size="page-action"
                render={<a href={props.continueHref} />}
              >
                {t("web.accountAccess.consent.continue")}
              </Button>
            )
          }
        >
          <FocusedPageLead>
            {t.rich("web.accountAccess.consent.goBack", {
              tool: () => <bdi>{props.tool}</bdi>,
            })}{" "}
            {t("web.accountAccess.consent.closeTab")}
          </FocusedPageLead>
        </FocusedPage>
      );
  }
}
