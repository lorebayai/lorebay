/** Browser-safe list sizes, live waits and form delays shared by server and client. */
export interface WebSettings {
  readonly lists: {
    readonly rows: number;
    readonly cards: number;
    readonly knowledgeRows: number;
    readonly largeRows: number;
    readonly auditRows: number;
    readonly spacesAtOnce: number;
    readonly previewReadsAtOnce: number;
    readonly searchAfter: number;
    readonly recentVisits: number;
  };
  readonly live: {
    readonly reconnectFirstMs: number;
    readonly reconnectLongestMs: number;
    readonly hintGapMs: number;
    readonly recheckMs: number;
    readonly sessionCheckMs: number;
    readonly previewRenewMs: number;
    readonly trimPollMs: number;
    readonly clockMs: number;
  };
  readonly forms: {
    readonly searchDelayMs: number;
    readonly toastMs: number;
    readonly botCheckWaitMs: number;
    readonly seenDelayMs: number;
    /** How long a decision that has just appeared takes no pointer press; 0 takes it at once. */
    readonly decisionPressDelayMs: number;
    /** How long a pending upload report is repeated, counted from the first such answer. */
    readonly uploadReportRetryMs: number;
    readonly diffCells: number;
  };
}

// Smallest "largest page" a server can be set to, so no web list size is refused.
export const MAX_LIST_PAGE = 100;

// The Feed shows at most the newest 50 unseen cards and links to each space's Activity for the rest.
export const FEED_UNSEEN_CAP = 50;

export const defaultWebSettings: WebSettings = Object.freeze({
  lists: Object.freeze({
    rows: 20,
    cards: 12,
    knowledgeRows: 60,
    largeRows: 50,
    auditRows: 100,
    spacesAtOnce: 8,
    previewReadsAtOnce: 8,
    searchAfter: 20,
    recentVisits: 5,
  }),
  live: Object.freeze({
    reconnectFirstMs: 1_000,
    reconnectLongestMs: 30_000,
    hintGapMs: 1_000,
    recheckMs: 10_000,
    sessionCheckMs: 30_000,
    previewRenewMs: 30_000,
    trimPollMs: 2_000,
    clockMs: 60_000,
  }),
  forms: Object.freeze({
    searchDelayMs: 180,
    toastMs: 10_000,
    botCheckWaitMs: 15_000,
    seenDelayMs: 55,
    decisionPressDelayMs: 600,
    uploadReportRetryMs: 60_000,
    diffCells: 250_000,
  }),
});

export function feedUnseenLimit(largeRows: number): number {
  return Math.min(largeRows, FEED_UNSEEN_CAP);
}

/** Browser-safe slice of server configuration passed to client components. */
export function pickWebSettings(settings: WebSettings): WebSettings {
  return Object.freeze({
    lists: Object.freeze({ ...settings.lists }),
    live: Object.freeze({ ...settings.live }),
    forms: Object.freeze({ ...settings.forms }),
  });
}
