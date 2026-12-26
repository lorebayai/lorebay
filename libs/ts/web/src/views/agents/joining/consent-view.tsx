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
import {
  useId,
  useState,
  type SubmitEventHandler,
  type ReactNode,
} from "react";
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
type ConsentOrg = ConsentParty & { address?: string };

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
  org?: ConsentOrg;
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

const words = consentWords.prompt;

function confirmLabel(request: ConsentRequest, tool: string) {
  if (request.kind === "add-tool") return words.continueAs(request.agent.name);
  return request.kind === "add-agent" ? words.add : words.connect(tool);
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
  if (request.kind === "add-tool")
    return words.continueHeading(request.agent.name);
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
    name: tool.verified ? tool.name : words.unverifiedName(tool.name),
    markLabel: tool.verified ? words.verified(tool.name) : undefined,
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
  const webReturn = tool.returnsTo?.kind === "web";
  if (request.kind === "connect" && tool.verified && webReturn) return null;
  return (
    <Notice variant="tinted" tone="warning">
      {words.startedIt}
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
  const { documentHost, returnsTo } = tool;
  if (!documentHost && !returnsTo) return null;
  // Only a first connection is opened by the tool; a later one opens from a link, on any device.
  const opened = request.kind === "connect";
  const goes =
    returnsTo?.kind === "web"
      ? (opened ? words.signInReturnsTo : words.signInWentTo)(returnsTo.domain)
      : returnsTo &&
        (opened ? words.signInReturnsHere : words.signInWentToProgram);
  return (
    <FocusedPageLead
      variant="aside"
      className={styles.breakable}
      lines={[documentHost && words.detailsFrom(documentHost), goes]}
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
          <span id={label}>{words.wherePosts}</span>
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
            {words.onlyYou}{" "}
            <span className={styles.change}>{words.changePosting}</span>
          </span>
        )}
        <span id={label} className={eitherAnswer ? styles.question : undefined}>
          {words.wherePosts}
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
            {option.address
              ? `${option.name} (${option.address})`
              : option.name}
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
  native,
  defaultDetailsOpen,
  children,
}: {
  tool: ConsentTool;
  org: ConsentOrg;
  person?: string;
  readOnly?: boolean;
  destination: ConsentPostDestination;
  /** The answer can change without script. */
  native: boolean;
  defaultDetailsOpen?: boolean;
  /** The posting question, under the three rows. */
  children?: ReactNode;
}) {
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
    const relay = shared ? words.sharedRelay : words.privateRelay;
    if (readOnly) return `${words.readsOnly(org.name)} ${relay}`;
    return shared ? `${words.canWork} ${relay}` : words.canWorkAndRelay;
  };
  const receives = (shared: boolean) => {
    const text = words.receives(tool.name, !shared);
    return tool.terms ? (
      <TermsLink href={tool.terms.href}>
        {text}, {words.terms(tool.terms.vendor)}
      </TermsLink>
    ) : (
      <>
        {text}. {words.unknownTerms}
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
            content: (
              <>
                {words.worksOnly(org.name)}
                {org.address && (
                  <span className={styles.orgAddress}>
                    <bdi dir="ltr">{org.address}</bdi>
                  </span>
                )}
              </>
            ),
          },
          { id: "work", icon: Layers, content: byAnswer(work) },
          { id: "terms", icon: BookOpen, content: byAnswer(receives) },
        ]}
      />
      {children}
      <Disclosure defaultOpen={defaultDetailsOpen}>
        <DisclosureTrigger variant="inline">{words.detail}</DisclosureTrigger>
        <DisclosurePanel>
          <FocusedPageFacts
            rows={[
              ...(person ? ([[words.actsFor, person]] as const) : []),
              [words.worksIn, words.only(org.name)],
              [
                words.posts,
                byAnswer((shared) =>
                  shared ? words.postsShared : words.postsPrivate,
                ),
              ],
              [
                words.can,
                <>
                  {readOnly ? words.onlyRead(org.name) : words.canDoWork}
                  {byAnswer((shared) =>
                    shared ? `. ${words.sharedRelay}` : words.passOnAnswers,
                  )}
                </>,
              ],
              [
                words.receivesLabel,
                <>
                  {byAnswer((shared) => words.receivesDetail(!shared))}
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
  const connect = request.kind === "connect";
  const already =
    request.kind === "add-agent"
      ? words.alreadyHere(request.connectedAgent)
      : request.kind === "add-tool" &&
        request.connectedTool &&
        words.alreadyOn(request.connectedTool);
  const destination = posting?.value ?? "private";
  const nativeForm =
    form?.native && posting?.kind === "choose" ? form.id : undefined;
  const disconnect = !myAgents
    ? words.disconnectByAgent
    : connect
      ? words.disconnect
      : words.disconnectOne;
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
          loadingLabel={
            request.kind === "add-agent" ? words.adding : words.connecting
          }
          onClick={
            form
              ? undefined
              : () => {
                  if (org && !offline && !busy) onConfirm(destination);
                }
          }
        >
          {confirmLabel(request, tool.name)}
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
      <ToolWarning tool={tool} request={request} />
      {request.kind === "add-tool" && org && (
        <FocusedPageLead className={styles.breakable}>
          {words.keeps(request.agent.name, org.name)}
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
            label={words.namespace}
            disabled={busy || offline}
          />
        ))}
      <SignInSource tool={tool} request={request} />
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
      {request.kind !== "connect" && already && (
        <FocusedPageLead variant="aside">
          {already}
          {request.asked && words.asked(request.asked)}
        </FocusedPageLead>
      )}
      {org && (
        <Permissions
          tool={tool}
          org={org}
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
          {consentWords.wrong_account.switch}
        </Button>
      }
    >
      <form id={form} action={action} />
    </FocusedPage>
  );
}

function outcomeTitle({
  state,
  request,
  tool,
  org,
}: Extract<ConsentViewProps, { state: "connected" | "canceled" }>) {
  if (state === "canceled")
    return request.kind === "connect"
      ? consentWords.canceled.connect(tool)
      : consentWords.canceled.add;
  if (request.kind === "add-agent")
    return consentWords.connected.addAgent(request.agent.name);
  return consentWords.connected.connect(tool, org);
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
    case "wrong_account":
      return <WrongAccount {...props} />;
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
          title={<h1 tabIndex={-1}>{outcomeTitle(props)}</h1>}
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
