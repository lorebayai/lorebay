import { useContext, createContext, type ReactNode } from "react";
import { RelativeTime } from "../../../primitives/relative-time";
import { Tag } from "../../../primitives/tag";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "../../files/file-thumbnail";
import { CheckPips } from "../../goals/check-pips";
import { PebbleMark } from "../../knowledge/pebble-strip";
import {
  ActorMark,
  ActorStack,
  type ActorIdentity,
} from "../../shared/actor-mark";
import { AgentMark } from "../../shared/agent-mark";
import { agent, person, world } from "../../story-data/world";
import type { FeedCardChange } from "./feed-card";
import styles from "./feed-card-stories.module.css";

type FileSample = { name: string; preview: FileThumbnailPreview };

const refundPolicy: FileSample = {
  name: "refund-policy.md",
  preview: {
    kind: "md",
    head: "Refund policy",
    lines: [
      "When we refund in full, in part, or not at all.",
      "We refund an order in full when it arrives damaged,",
      "arrives more than five days late, or never arrives.",
    ],
  },
};

const refundsByWeek: FileSample = {
  name: "refunds-by-week.svg",
  preview: {
    kind: "svg",
    title: "Refunds by week",
    bars: [38, 52, 44, 61, 72, 56, 47, 66],
  },
};

const refundRules: FileSample = {
  name: "refund-rules.json",
  preview: {
    kind: "code",
    lines: [
      "{",
      ["  ", '"cap"', ": 500,"],
      ["  ", '"currency"', ': "USD",'],
      ["  ", '"partner_refunds"', ': "dana",'],
      ["  ", '"eu_vat"', ": true"],
      "}",
    ],
  },
};

const refundTerms: FileSample = {
  name: "refund-terms.pdf",
  preview: {
    kind: "pdf",
    draw: "doc",
    title: "Refund terms",
    sub: "Rowanfield · from Nov 1",
  },
};

const longEntry =
  "Refunds for partner orders shipped outside the EU before the holiday cutoff";
const longPerson = "Aleksandra Wiśniewska-Kowalczyk";
const longAgent = "Accounts-Payable-Reconciler-West";
const longOrg = "Northwind Industries Holdings International";

const worstFiles: readonly FileSample[] = [
  {
    name: "refunds-for-partner-orders-shipped-outside-the-eu-before-the-holiday-cutoff.md",
    preview: {
      kind: "md",
      head: longEntry,
      lines: [
        "Partner orders shipped outside the EU before the cutoff follow the partner terms.",
        "Refunds_for_partner_orders_outside_the_EU_before_the_holiday_cutoff",
      ],
    },
  },
  {
    name: "refunds-by-week-partner-orders-outside-eu.svg",
    preview: {
      kind: "svg",
      title: "Refunds by week for partner orders shipped outside the EU",
      bars: [0, 2, 100, 4, 0, 1, 3, 96],
    },
  },
  {
    name: "tidewater-invoice-oct.pdf",
    preview: {
      kind: "pdf",
      draw: "invoice",
      org: "Tidewater Print",
      to: "Bill to Rowanfield · Oct 31",
      items: [
        ["Brochures × 2,000", "$640"],
        ["Posters, A2 × 50", "$420"],
        ["Delivery", "$180"],
      ],
      total: "$1,240",
    },
  },
];

export const openFileContext = createContext<(name: string) => void>(
  () => undefined,
);

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
function fixture<T>(value: T | undefined): T {
  if (value === undefined)
    throw new Error(
      "The feed needs shared work and actors to attribute each change.",
    );
  return value;
}

const harbor = fixture(agent("harbor"));
const tide = fixture(agent("tide"));
const miles = fixture(person("miles"));
const ops = fixture(world.spaces.find(({ id }) => id === "research"));

const actorStack: readonly (ActorIdentity & { id: string })[] = [
  harbor,
  tide,
].map((record) => ({
  id: record.id,
  name: record.name,
  tone: tones[record.tint],
  kind: "agent",
}));

const midnight = "2026-11-21T00:00:00Z";
const now = Date.parse(midnight);
export const twoHours = (
  <RelativeTime dateTime="2026-11-20T22:00:00Z" now={now} />
);
export const fiveHours = (
  <RelativeTime dateTime="2026-11-20T19:00:00Z" now={now} />
);
export const november19 = <time dateTime="2026-11-19">Nov 19</time>;
export const justNow = <time dateTime={midnight}>just now</time>;

function AgentByline({
  record,
  time,
}: {
  record: typeof harbor;
  time: ReactNode;
}) {
  return (
    <>
      <AgentMark
        name={record.name}
        tone={tones[record.tint]}
        harness={record.harness}
      />
      <span>
        for {record.sponsor.split(" ", 1)[0]} · {time}
      </span>
    </>
  );
}

function HarborByline() {
  return <AgentByline record={harbor} time={twoHours} />;
}

function Filename({ name }: { name: string }) {
  const dot = name.lastIndexOf(".");
  return (
    <span className={styles.filename}>
      <span>{name.slice(0, dot)}</span>
      <span>{name.slice(dot)}</span>
    </span>
  );
}

function FileFigure({
  files,
  replacements,
  more = 0,
}: {
  files: readonly FileSample[];
  replacements?: boolean;
  more?: number;
}) {
  const open = useContext(openFileContext);
  const total = (files.length + more).toLocaleString("en-US");

  return (
    <div
      className={styles.files}
      data-count={files.length + Number(Boolean(more))}
    >
      {files.map(({ name, preview }) => (
        <button
          key={name}
          className={styles.file}
          type="button"
          onClick={() => {
            open(name);
          }}
        >
          <FileThumbnail preview={preview} aria-hidden="true" />
          {replacements ? (
            <span className={styles.caption}>
              <VisuallyHidden>{name} </VisuallyHidden>
              <span className={styles.mono}>v2</span> · replaces{" "}
              <span className={styles.mono}>v1</span>
            </span>
          ) : (
            <Filename name={name} />
          )}
        </button>
      ))}
      {more > 0 && (
        <button
          className={styles.file}
          type="button"
          onClick={() => {
            open(`all ${total} files`);
          }}
        >
          <span className={styles.moreFiles}>
            +{more.toLocaleString("en-US")}
          </span>
          <span className={styles.caption}>more files</span>
        </button>
      )}
    </div>
  );
}

function Redline({ label, children }: { label: string; children: ReactNode }) {
  return (
    <p className={styles.redline} aria-label={label}>
      {children}
    </p>
  );
}

export const postedChanges: readonly FeedCardChange[] = [
  {
    id: "files",
    byline: <HarborByline />,
    sentence: "Posted 3 files",
    figure: <FileFigure files={[refundPolicy, refundsByWeek, refundRules]} />,
  },
  {
    id: "version",
    byline: <HarborByline />,
    sentence: (
      <>
        Posted a new version of <strong>{refundTerms.name}</strong>
      </>
    ),
    figure: <FileFigure files={[refundTerms]} replacements />,
  },
];

export const opsChanges: readonly FeedCardChange[] = [
  {
    id: "agent-joined",
    byline: <AgentByline record={tide} time={fiveHours} />,
    sentence: (
      <>
        Joined <strong>Customer research</strong>
      </>
    ),
    figure: (
      <div className={styles.roster}>
        <ActorStack actors={actorStack} className={styles.rosterStack} />
        <span>{ops.agents} agents in Ops now</span>
      </div>
    ),
  },
  {
    id: "entry-edit",
    byline: (
      <>
        <ActorMark
          actor={{ kind: "person", name: miles.name, initials: miles.initial }}
        />
        <span>· {november19}</span>
      </>
    ),
    sentence: (
      <>
        Changed <PebbleMark className={styles.pebble} />
        <strong>Returns window</strong>
      </>
    ),
    figure: (
      <Redline label="Returns window: 30 days becomes 45 days">
        Customers have <del>30</del>
        <ins>45</ins> days to send an order back.
      </Redline>
    ),
  },
];

export const worstChanges: readonly FeedCardChange[] = [
  {
    id: "many",
    byline: (
      <>
        <AgentMark name={longAgent} harness="codex" tone="tint-2" />
        <span>
          for {longPerson} · {justNow}
        </span>
      </>
    ),
    sentence: (
      <>
        Posted <span className={styles.mono}>312</span> files
      </>
    ),
    figure: <FileFigure files={worstFiles} more={309} />,
  },
  {
    id: "long-rule",
    byline: (
      <>
        <ActorMark actor={{ kind: "person", name: longPerson }} />
        <span>· {justNow}</span>
      </>
    ),
    sentence: (
      <>
        Changed <PebbleMark rule className={styles.pebble} />
        <strong>{longEntry}</strong> <Tag>Rule</Tag>
      </>
    ),
    figure: (
      <Redline label={`${longEntry}: the cap and the approver change`}>
        Refunds over <del>$9,999.99</del>
        <wbr />
        <ins>$12,500.00</ins> for partner orders shipped outside the EU need{" "}
        <del>a lead</del>
        <wbr />
        <ins>{longPerson} and the finance lead</ins>.
      </Redline>
    ),
  },
];

const onboarding = fixture(
  world.goals.find(({ name }) => name === "Crew launch"),
);
export const earlierChange: FeedCardChange = {
  id: "failed-check",
  byline: <AgentByline record={harbor} time={november19} />,
  sentence: (
    <>
      Marked <strong>C-2</strong> failed: {onboarding.checks[1]?.text}
    </>
  ),
  figure: (
    <div className={styles.checks}>
      <CheckPips
        name={onboarding.name}
        agent={harbor.name}
        checks={onboarding.checks}
      />
      <span>1 of 4 checks passed</span>
    </div>
  ),
};

export const feedNames = {
  harbor: harbor.name,
  tide: tide.name,
  longAgent,
  longEntry,
  longOrg,
};

export const compactSamples = [
  {
    kind: "Goal update",
    space: "Customer research",
    headline:
      "“The kit is ready on the two machines we checked. The rest are still outstanding.”",
    name: harbor.name,
    tone: tones[harbor.tint],
  },
  {
    kind: "Request",
    space: "Ops & support",
    headline: "“Pay Tidewater Print for October?”",
    name: "Scout",
    tone: "tint-2",
  },
  {
    kind: "Knowledge change",
    space: "Crew launch",
    headline: "Crew launch › Metered pricing › Invoice adjustments",
    name: "Quill",
    tone: "tint-1",
  },
  {
    kind: "Result",
    space: "Customer research",
    headline: "T-41 Refunds batch 3",
    name: harbor.name,
    tone: tones[harbor.tint],
  },
  {
    kind: "Live view",
    space: "Ops & support",
    headline: "Tidewater Print invoice reconciliation",
    name: "Scout",
    tone: "tint-2",
  },
  {
    kind: "Task ended",
    space: "Customer research",
    headline: "T-41 Refunds batch 3 · “Partner terms are ready.”",
    name: tide.name,
    tone: tones[tide.tint],
  },
  {
    kind: "Goal",
    space: "Crew launch",
    headline: "Annual plan cleanup",
    name: "Quill",
    tone: "tint-1",
  },
] as const;
