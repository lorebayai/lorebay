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
import { HarnessLogo } from "@lorebay/ui/harness-logo";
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
import { useId, type SubmitEventHandler, type ReactNode } from "react";
import { consentWords } from "../../../tables/consent";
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
      connectedTool: string;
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
      value: ConsentPostDestination | null;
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
      continueHref?: string;
    }
  | {
      state: "refused";
      cause: ConsentRefusalCause;
      host?: string;
      retryMinutes?: number;
    }
  | { state: "loading" | "lapsed" };

const words = consentWords.prompt;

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
  if (request.kind === "add-tool")
    return words.addToolHeading(tool, request.agent.name);
  if (request.kind === "add-agent")
    return words.addAgentHeading(tool, request.agent.name);
  return (
    <>
      {words.connectHeading(tool)}{" "}
      <span className={styles.person}>{request.person}</span>
      {org && <> {words.connectNamespace(org)}</>}
    </>
  );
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
  const toolParty = {
    name: tool.name,
    markLabel: tool.verified ? words.verified(tool.name) : undefined,
    mark:
      tool.verified && tool.mark ? (
        <HarnessLogo
          harness={tool.mark}
          variant="brand"
          presentation="nested"
        />
      ) : (
        <Icon icon={Plug} size="md" />
      ),
  };
  if (request.kind === "connect")
    return <FocusedPageParties from={toolParty} to={tileParty(org)} />;
  const agent = {
    ...tileParty(request.agent),
    supplement: request.agent.harness && (
      <HarnessLogo
        harness={request.agent.harness}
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

function ToolWarning({ tool }: { tool: ConsentTool }) {
  if (!tool.verified)
    return (
      <Notice variant="tinted" tone="warning">
        {words.unverified(tool.name)}
      </Notice>
    );
  if (tool.returnsTo?.kind === "computer")
    return (
      <Notice variant="tinted" tone="warning">
        {words.computerWarning(tool.name)}
      </Notice>
    );
  return null;
}

function DocumentSource({ tool }: { tool: ConsentTool }) {
  if (!tool.documentHost) return null;
  const returns =
    tool.returnsTo?.kind === "web"
      ? words.signInReturnsTo(tool.returnsTo.domain)
      : tool.returnsTo && words.signInReturnsHere;
  return (
    <FocusedPageLead
      variant="aside"
      className={styles.breakable}
      lines={[words.detailsFrom(tool.documentHost), returns]}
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

const destinations = [
  { value: "private", label: words.private },
  { value: "shared", label: words.shared },
] as const;

function PostingOptions({
  posting,
  busy,
  nativeForm,
}: {
  posting: PostChoice;
  busy?: boolean;
  nativeForm?: string;
}) {
  const label = useId();
  const options = destinations.map((destination) => ({
    ...destination,
    ...(posting.kind === "choose" && destination.value === "private"
      ? { description: words.privateWarning }
      : {}),
  }));
  function pick(value: string | null) {
    if (
      posting.kind === "choose" &&
      (value === "private" || value === "shared")
    )
      posting.onChange(value);
  }
  return (
    <section aria-labelledby={label}>
      <FocusedPageLead variant="aside">
        <span id={label}>{words.wherePosts}</span>
      </FocusedPageLead>
      {nativeForm && posting.kind === "choose" ? (
        <NativeRadioGroup
          aria-labelledby={label}
          name="posting"
          form={nativeForm}
          options={options}
          defaultValue={posting.value ?? undefined}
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
          {options.map(({ value, label: text, description }) => (
            <RadioOption
              key={value}
              value={value}
              label={text}
              description={description}
            />
          ))}
        </RadioGroup>
      )}
    </section>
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
  const id = useId();
  return (
    <form
      action={form.action}
      onSubmit={form.onSubmit}
      className={styles.review}
    >
      <input type="hidden" name="intent" value="review_namespace" />
      <label htmlFor={id}>{words.namespace}</label>
      <NativeSelect
        id={id}
        name="namespace"
        defaultValue={pick.value}
        onPicked={pick.onChange}
        disabled={disabled}
        required
      >
        <option value="">{words.chooseNamespace}</option>
        {pick.options.map((option) => (
          <option key={option.id} value={option.id}>
            {option.name}
          </option>
        ))}
      </NativeSelect>
      <Button type="submit" size="lg" disabled={disabled} focusableWhenDisabled>
        {words.review}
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
  defaultDetailsOpen,
}: {
  tool: ConsentTool;
  org: string;
  person?: string;
  readOnly?: boolean;
  destination: ConsentPostDestination | null;
  defaultDetailsOpen?: boolean;
}) {
  const shared = destination === "shared";
  const relay =
    destination === null ? "" : shared ? words.sharedRelay : words.privateRelay;
  const viewer = words.readsOnly(org);
  const receives = words.receives(tool.name);
  const returns =
    tool.returnsTo?.kind === "web"
      ? tool.returnsTo.domain
      : tool.returnsTo && words.computer;

  return (
    <>
      <FocusedPagePermissions
        rows={[
          { id: "org", icon: ShieldCheck, content: words.worksOnly(org) },
          {
            id: "work",
            icon: Layers,
            content: readOnly
              ? [viewer, relay].filter(Boolean).join(" ")
              : shared
                ? relay
                : destination === null
                  ? words.canWork
                  : words.canWorkAndRelay,
          },
          {
            id: "terms",
            icon: BookOpen,
            content: tool.terms ? (
              <TermsLink href={tool.terms.href}>
                {receives}, {words.terms(tool.terms.vendor)}
              </TermsLink>
            ) : (
              <>
                {receives}. {words.unknownTerms}
              </>
            ),
          },
        ]}
      />
      <Disclosure defaultOpen={defaultDetailsOpen}>
        <DisclosureTrigger variant="inline">{words.detail}</DisclosureTrigger>
        <DisclosurePanel>
          <FocusedPageFacts
            rows={[
              ...(person ? ([[words.actsFor, person]] as const) : []),
              ...(returns ? ([[words.returnsTo, returns]] as const) : []),
              [words.worksIn, words.only(org)],
              [
                words.posts,
                destination === null
                  ? words.choosePosting
                  : shared
                    ? words.postsShared
                    : words.postsPrivate,
              ],
              [
                words.can,
                <>
                  {readOnly ? words.onlyRead(org) : words.canDoWork}
                  {destination === null
                    ? ""
                    : shared
                      ? `. ${relay}`
                      : words.passOnAnswers}
                </>,
              ],
              [
                words.receivesLabel,
                <>
                  {words.receivesDetail(destination === "private")}
                  {tool.terms && (
                    <>
                      ,{" "}
                      <TermsLink href={tool.terms.href}>
                        {words.terms(tool.terms.vendor)}
                      </TermsLink>
                    </>
                  )}
                  . {words.retention(tool.name)}
                </>,
              ],
            ]}
          />
        </DisclosurePanel>
      </Disclosure>
    </>
  );
}

function Prompt({
  tool,
  org,
  namespacePick,
  request,
  posting,
  readOnly,
  defaultDetailsOpen,
  busy,
  offline,
  refusal,
  onConfirm,
  onCancel,
  form,
}: ConsentPrompt) {
  const connect = request.kind === "connect";
  const destination = posting ? posting.value : "private";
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
          variant="primary"
          size="lg"
          disabled={!org || (!form?.native && destination === null) || offline}
          type={form ? "submit" : "button"}
          form={form?.id}
          name={form ? "decision" : undefined}
          value={form ? "connect" : undefined}
          loading={busy}
          loadingLabel={connect ? words.connecting : words.adding}
          onClick={
            form
              ? undefined
              : () => {
                  if (org && destination !== null && !offline && !busy)
                    onConfirm(destination);
                }
          }
        >
          {connect ? words.connect(tool.name) : words.add}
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
          {words.cancel}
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
            label={words.namespace}
            disabled={busy || offline}
          />
        ))}
      <ToolWarning tool={tool} />
      <DocumentSource tool={tool} />
      {offline && (
        <Notice variant="tinted" tone="warning" role="alert">
          {words.offline}
        </Notice>
      )}
      {refusal && (
        <Notice variant="tinted" tone="warning" role="alert">
          {refusal}
        </Notice>
      )}
      {request.kind !== "connect" && (
        <FocusedPageLead variant="aside">
          {request.kind === "add-tool"
            ? words.alreadyOn(request.connectedTool)
            : words.alreadyHere(request.connectedAgent)}
          {request.asked && words.asked(request.asked)}
        </FocusedPageLead>
      )}
      {org && (
        <Permissions
          tool={tool}
          org={org.name}
          person={connect ? undefined : request.person}
          readOnly={readOnly}
          destination={destination}
          defaultDetailsOpen={defaultDetailsOpen}
        />
      )}
      {posting && (org || !form?.native) && (
        <PostingOptions
          posting={posting}
          busy={busy}
          nativeForm={form?.native ? form.id : undefined}
        />
      )}
      {destination !== null && (
        <Notice variant="inline" tone="info" role="status">
          {destination === "private"
            ? words.personalDisclosure
            : words.noPersonalContext}
        </Notice>
      )}
      <FocusedPageLead variant="aside">{words.disconnect}</FocusedPageLead>
    </FocusedPage>
  );
}

function outcomeTitle(
  state: "connected" | "canceled",
  request: ConsentRequest,
  tool: string,
) {
  if (state === "canceled")
    return request.kind === "connect"
      ? consentWords.canceled.connect(tool)
      : consentWords.canceled.add;
  if (request.kind === "add-tool")
    return consentWords.connected.addTool(tool, request.agent.name);
  if (request.kind === "add-agent")
    return consentWords.connected.addAgent(request.agent.name);
  return consentWords.connected.connect(tool);
}

function Stopped({ title, lead }: { title: string; lead: readonly string[] }) {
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
  switch (props.state) {
    case "prompt":
      return <Prompt {...props} />;
    case "loading":
      return (
        <FocusedPageLoading label={consentWords.loading} shape="consent" />
      );
    case "lapsed":
      return <Stopped {...consentWords.lapsed} />;
    case "refused": {
      const { title, causes, nothing } = consentWords.refused;
      const reason = causes[props.cause](props.host, props.retryMinutes);
      return <Stopped title={title} lead={[reason, nothing]} />;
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
          title={
            <h1 tabIndex={-1}>
              {outcomeTitle(props.state, props.request, props.tool)}
            </h1>
          }
          primaryAction={
            props.continueHref && (
              <Button
                variant="primary"
                size="page-action"
                render={<a href={props.continueHref} />}
              >
                {consentWords.continue}
              </Button>
            )
          }
        >
          <FocusedPageLead>
            {consentWords[props.state].lead(props.tool)}
          </FocusedPageLead>
        </FocusedPage>
      );
    }
  }
}
