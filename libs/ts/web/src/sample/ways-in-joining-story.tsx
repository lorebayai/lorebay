"use client";

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ConsentView,
  type ConsentPostDestination,
  type ConsentRequest,
  type ConsentViewProps,
} from "../views/agents/joining/consent-view";
import { ConnectorView } from "../views/agents/joining/connector-view";
import {
  connectorFixture,
  connectorStates,
  consentFixture,
  consentNamespaces,
  consentStates,
  consentTools,
} from "./ways-in";
import styles from "./ways-in-joining-story.module.css";

export type ConsentStoryState = keyof typeof consentStates;
export type ConnectorStoryState = keyof typeof connectorStates;
type ConsentScreen = ConsentViewProps["state"];

export type ConsentStoryProps = {
  state: ConsentStoryState;
  outcome?: "connected" | "lapsed" | "offline";
};

function consentData(state: ConsentStoryState) {
  const viewer = state === "viewer";
  const request: ConsentRequest =
    state.startsWith("add-tool") ||
    state === "added-tool" ||
    state === "add-canceled"
      ? consentFixture.addTool
      : state === "add-agent" || state === "added-agent"
        ? consentFixture.addAgent
        : viewer
          ? { kind: "connect", person: consentFixture.viewer }
          : consentFixture.connect;
  const choices =
    state === "choose-posting" ||
    state === "posts-shared" ||
    state === "declared-shared" ||
    state === "declared-private";

  if (state === "short" || state === "worst-case") {
    const data =
      state === "short" ? consentFixture.short : consentFixture.worst;
    return {
      tool: { ...consentTools.cursor, name: data.tool, terms: undefined },
      org: {
        ...consentFixture.org,
        name: data.org,
        initial: data.initial,
        address: data.address,
      },
      request: { kind: "connect", person: data.person } as const,
    };
  }

  if (state === "from-document" || state === "from-document-local") {
    const tool =
      state === "from-document"
        ? consentTools.fromDocument
        : consentTools.fromDocumentLocal;
    return { tool, request, choices, org: consentFixture.org };
  }

  if (state === "add-tool-web" || state === "add-tool-long-domain") {
    const tool =
      state === "add-tool-web"
        ? consentTools.codex
        : consentTools.ledgerLongDomain;
    return { tool, request, org: consentFixture.org };
  }

  const tool =
    request.kind !== "connect" ||
    state === "this-computer" ||
    state === "connected-local"
      ? consentTools.claudeCode
      : state === "unverified" || state === "connected-unverified"
        ? consentTools.cursor
        : state === "unknown-terms"
          ? { ...consentTools.cursor, terms: undefined }
          : state === "declared-private"
            ? consentTools.codex
            : choices
              ? consentTools.ledger
              : consentTools.codex;
  return { tool, request, org: consentFixture.org };
}

function initialScreen(state: ConsentStoryState): ConsentScreen {
  switch (state) {
    case "connected":
    case "connected-local":
    case "connected-unverified":
    case "added-tool":
    case "added-agent":
      return "connected";
    case "canceled":
    case "add-canceled":
      return "canceled";
    case "lapsed":
    case "loading":
    case "refused":
      return state;
    case "wrong-account":
      return "wrong_account";
    default:
      return "prompt";
  }
}

function ConsentFlow({ state, outcome }: ConsentStoryProps) {
  const { tool, org, request } = consentData(state);
  const [screen, setScreen] = useState<ConsentScreen>(() =>
    initialScreen(state),
  );
  const [namespace, setNamespace] = useState("");
  const [confirmedNamespace, setConfirmedNamespace] = useState<string>();
  const [posting, setPosting] = useState<ConsentPostDestination>(
    state === "posts-shared" || state === "declared-shared"
      ? "shared"
      : "private",
  );
  const [busy, setBusy] = useState(state === "slow");
  const [offline, setOffline] = useState(state === "offline");
  const pending = useRef<number>(undefined);
  const region = useRef<HTMLDivElement>(null);
  const previous = useRef(screen);

  useEffect(
    () => () => {
      window.clearTimeout(pending.current);
    },
    [],
  );

  useLayoutEffect(() => {
    if (screen !== previous.current) {
      region.current?.querySelector("h1")?.focus();
      previous.current = screen;
    }
  }, [screen]);

  function confirm(destination: ConsentPostDestination) {
    if (pending.current !== undefined) return;
    setPosting(destination);
    setBusy(true);
    setOffline(false);
    pending.current = window.setTimeout(() => {
      pending.current = undefined;
      setBusy(false);
      const next =
        outcome ?? (state === "expires-on-connect" ? "lapsed" : "connected");
      if (next === "offline") {
        setOffline(true);
      } else {
        setScreen(next);
      }
    }, 500);
  }

  function cancel() {
    window.clearTimeout(pending.current);
    pending.current = undefined;
    setScreen("canceled");
  }

  const choosingNamespace = state === "choose-org";
  const options = consentNamespaces;
  const selectedOrg = options.find(({ id }) => id === confirmedNamespace);
  const shownOrg = choosingNamespace
    ? selectedOrg && {
        ...selectedOrg,
        initial: selectedOrg.letter,
      }
    : org;
  const prompt = {
    state: "prompt",
    tool,
    org: shownOrg,
    namespacePick:
      choosingNamespace && !selectedOrg
        ? {
            options,
            value: namespace,
            onChange: setNamespace,
            onContinue: () => {
              if (namespace) setConfirmedNamespace(namespace);
            },
          }
        : undefined,
    onChangeNamespace:
      choosingNamespace && selectedOrg
        ? () => {
            setConfirmedNamespace(undefined);
          }
        : undefined,
    request,
    readOnly: state === "viewer",
    defaultDetailsOpen: state === "expanded" || state === "worst-case",
    busy,
    offline,
    myAgents: true,
    onConfirm: confirm,
    onCancel: cancel,
  } as const;

  let view: ConsentViewProps;
  switch (screen) {
    case "prompt":
      view = {
        ...prompt,
        posting:
          state === "declared-shared"
            ? { kind: "declared", value: "shared" }
            : state === "declared-private" || request.kind !== "connect"
              ? { kind: "declared", value: "private" }
              : { kind: "choose", value: posting, onChange: setPosting },
      };
      break;
    case "connected":
    case "canceled":
      view = {
        state: screen,
        tool: tool.name,
        request,
        org: shownOrg?.name,
      };
      break;
    case "lapsed":
    case "used":
    case "dead":
    case "loading":
      view = { state: screen };
      break;
    case "wrong_account":
      view = {
        state: screen,
        message: consentFixture.wrongAccount,
        action: () => {
          setScreen("prompt");
        },
      };
      break;
    case "refused":
      view = {
        state: screen,
        cause: "redirect_uri_not_listed",
        host: "desktop.ledger.example",
      };
      break;
  }

  return (
    <div ref={region}>
      <ConsentView {...view} />
    </div>
  );
}

export function ConsentStory(props: ConsentStoryProps) {
  return <ConsentFlow key={props.state} {...props} />;
}

export function ConnectorStory({ state }: { state: ConnectorStoryState }) {
  if (state === "loading") return <ConnectorView state="loading" />;
  const {
    title,
    name,
    address,
    shortAddress,
    longAddress,
    settings,
    diagrams,
  } = connectorFixture;
  return (
    <div className={state === "narrow" ? styles.narrow : undefined}>
      <ConnectorView
        key={state}
        state="ready"

        title={title}
        name={name}
        address={
          state === "no-address"
            ? undefined
            : state === "short"
              ? shortAddress
              : state === "worst-case"
                ? longAddress
                : address
        }
        settings={settings}
        diagrams={diagrams}
        addressCopied={state === "copied"}
      />
    </div>
  );
}
