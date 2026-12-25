import type {
  ConsentRefusalCause,
  ConsentViewProps,
} from "../views/agents/joining/consent-view";

type ConsentWords = {
  prompt: {
    connectHeading: (tool: string) => string;
    connectNamespace: (namespace: string) => string;
    continueHeading: (agent: string) => string;
    keeps: (agent: string, namespace: string) => string;
    continueAs: (agent: string) => string;
    addAgentHeading: (tool: string, agent: string) => string;
    connect: (tool: string) => string;
    connecting: string;
    add: string;
    adding: string;
    cancel: string;
    namespace: string;
    chooseNamespace: string;
    review: string;
    verified: (tool: string) => string;
    unverifiedName: (tool: string) => string;
    startedIt: string;
    detailsFrom: (host: string) => string;
    signInReturnsTo: (domain: string) => string;
    signInReturnsHere: string;
    signInWentTo: (domain: string) => string;
    signInWentToProgram: string;
    alreadyOn: (tool: string) => string;
    alreadyHere: (agent: string) => string;
    asked: (when: string) => string;
    offline: string;
    disconnect: string;
    disconnectOne: string;
    disconnectByAgent: string;
    onlyYou: string;
    changePosting: string;
    wherePosts: string;
    private: string;
    shared: string;
    worksOnly: (namespace: string) => string;
    readsOnly: (namespace: string) => string;
    receives: (tool: string, personal: boolean) => string;
    unknownTerms: string;
    terms: (vendor: string) => string;
    sharedRelay: string;
    privateRelay: string;
    canWork: string;
    canWorkAndRelay: string;
    detail: string;
    actsFor: string;
    worksIn: string;
    only: (namespace: string) => string;
    posts: string;
    postsShared: string;
    postsPrivate: string;
    can: string;
    onlyRead: (namespace: string) => string;
    canDoWork: string;
    passOnAnswers: string;
    receivesLabel: string;
    receivesDetail: (personal: boolean) => string;
    retention: (tool: string) => string;
  };
  loading: string;
  continue: string;
  lapsed: { title: string; lead: readonly string[] };
  wrong_account: { switch: string };
  refused: {
    title: string;
    causes: Record<
      ConsentRefusalCause,
      (host?: string, retryMinutes?: number) => string
    >;
    nothing: string;
  };
  connected: {
    connect: (tool: string, namespace?: string) => string;
    addAgent: (agent: string) => string;
    lead: (tool: string) => string;
  };
  canceled: {
    connect: (tool: string) => string;
    add: string;
    lead: (tool: string) => string;
  };
};

const returnToTool = (tool: string) =>
  `Go back to ${tool}. You can close this tab.`;

const site = (host?: string) => host ?? "the app's site";
const tellMaker = "Tell the people who make the app.";
const wait = (minutes?: number) => {
  if (minutes === undefined) return "a few minutes";
  return minutes === 1 ? "1 minute" : `${String(minutes)} minutes`;
};

export const consentWords = {
  prompt: {
    connectHeading: (tool) => `${tool} wants to act for`,
    connectNamespace: (namespace) => `in ${namespace}`,
    continueHeading: (agent) => `Continue as ${agent}?`,
    keeps: (agent, namespace) =>
      `It keeps ${agent}'s tasks and spaces in ${namespace}.`,
    continueAs: (agent) => `Continue as ${agent}`,
    addAgentHeading: (tool, agent) =>
      `Add a second agent, ${agent}, to this ${tool}?`,
    connect: (tool) => `Connect ${tool}`,
    connecting: "Connecting…",
    add: "Add",
    adding: "Adding…",
    cancel: "Cancel",
    namespace: "Which namespace should this tool work in?",
    chooseNamespace: "Choose a namespace",
    review: "Review permissions",
    verified: (tool) => `${tool}, verified`,
    unverifiedName: (tool) => `${tool} · unverified`,
    startedIt: "Only continue if you just started this yourself.",
    detailsFrom: (host) => `App details come from ${host}.`,
    signInReturnsTo: (domain) => `Sign-in returns to ${domain}.`,
    signInReturnsHere: "Sign-in returns to this computer.",
    signInWentTo: (domain) => `Its sign-in went to ${domain}.`,
    signInWentToProgram: "Its sign-in went to a program on a computer.",
    alreadyOn: (tool) => `Already on ${tool}`,
    alreadyHere: (agent) => `Already here: ${agent}`,
    asked: (when) => ` · Asked ${when}`,
    offline: "You're offline, so nothing was sent. Try again when you're back.",
    disconnect: "Disconnect it any time on My agents.",
    disconnectOne:
      "Disconnect the agent, or this tool alone, any time on My agents.",
    disconnectByAgent: "Ask your agent to disconnect it any time.",
    onlyYou: "Only you read its replies. Do others read them?",
    changePosting: "Change this.",
    wherePosts: "Where does this tool post?",
    private: "Only to you",
    shared: "In a shared team channel",
    worksOnly: (namespace) => `Works only in ${namespace}.`,
    readsOnly: (namespace) =>
      `Can only read in the ${namespace} spaces it joins.`,
    receives: (tool, personal) =>
      `${tool} gets what it reads there${personal ? " and your Personal context" : ", but no Personal context"}`,
    unknownTerms: "Lorebay doesn't know this tool's data terms.",
    terms: (vendor) => `under ${vendor}'s terms`,
    sharedRelay: "This chat gets links. Open Lorebay to answer.",
    privateRelay: "Can pass on your answers.",
    canWork: "Can work in the spaces it joins.",
    canWorkAndRelay:
      "Can work in the spaces it joins and pass on your answers.",
    detail: "What exactly",
    actsFor: "Acts for",
    worksIn: "Works in",
    only: (namespace) => `${namespace} only. Each org connects separately.`,
    posts: "Posts",
    postsShared: "in a shared team channel",
    postsPrivate: "only to you",
    can: "It can",
    onlyRead: (namespace) => `only read in the ${namespace} spaces it joins`,
    canDoWork:
      "do work and propose edits, never approve its own work, in the spaces it joins",
    passOnAnswers: "; pass on your answers, in your words",
    receivesLabel: "Receives",
    receivesDetail: (personal) =>
      `what it reads there: the Rules, ${personal ? "your Personal context, " : ""}the Knowledge index, tasks, requests and the files it reads, on your authority`,
    retention: (tool) =>
      `Lorebay can't check how long ${tool} keeps it or whether it trains on it.`,
  },
  loading: "Loading Consent…",
  continue: "Continue",
  lapsed: {
    title: "This link has lapsed",
    lead: ["Ask your agent to join again.", "It gives you a new one."],
  },
  wrong_account: { switch: "Use another account" },
  refused: {
    title: "This app can't connect",
    causes: {
      address: () => `Lorebay can't use this app's address. ${tellMaker}`,
      client_id_mismatch: (host) =>
        `The app details at ${site(host)} belong to another address. ${tellMaker}`,
      invalid_document: (host) =>
        `Lorebay can't use the app details at ${site(host)}. ${tellMaker}`,
      limited: (_, minutes) =>
        `Lorebay has checked too many apps just now. Try again in ${wait(minutes)}.`,
      redirect_uri_not_listed: (host) =>
        `The app details at ${site(host)} don't list where this sign-in would return. ${tellMaker}`,
      response: (host) =>
        `${site(host)} didn't answer with the app's details. ${tellMaker}`,
      too_large: (host) =>
        `The app details at ${site(host)} are too large. ${tellMaker}`,
      unreachable: (host) =>
        `Lorebay couldn't reach ${site(host)}. Try again in a few minutes, or ask your server's administrator.`,
    },
    nothing: "Nothing was connected.",
  },
  connected: {
    connect: (tool, namespace) =>
      namespace
        ? `${tool} is connected to ${namespace}`
        : `${tool} is connected`,
    addAgent: (agent) => `${agent} is added`,
    lead: returnToTool,
  },
  canceled: {
    connect: (tool) => `${tool} wasn't connected`,
    add: "Nothing was added",
    lead: returnToTool,
  },
} satisfies Record<ConsentViewProps["state"], unknown> & ConsentWords;
