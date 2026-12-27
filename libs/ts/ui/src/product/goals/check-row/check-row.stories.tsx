import type { Meta, StoryObj } from "@storybook/react-vite";
import { ListChecks } from "lucide-react";
import { useState } from "react";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { EnlargedText } from "../../story-data/enlarged-text";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { rightToLeft } from "../../story-data/right-to-left";
import { agent, world } from "../../story-data/world";
import type { CheckPipState } from "../check-pips";
import { CheckListRow } from "./check-list-row";
import { CheckPage } from "./check-page";
import { CheckRow, type CheckRowProps } from "./check-row";
import {
  judgmentRow,
  standInJudgmentRow,
  targetRow,
} from "./check-row.examples";
import styles from "./check-row-stories.module.css";

const meta = {
  title: "Product/Goals/CheckRow",
  component: CheckRow,
  parameters: { layout: "padded" },
  decorators: [
    (Story, { parameters }) =>
      parameters.phoneShell ? (
        <Story />
      ) : (
        <main>
          <VisuallyHidden render={<h1 />}>Goal checks</VisuallyHidden>
          <Story />
        </main>
      ),
  ],
} satisfies Meta<typeof CheckRow>;

export default meta;
type Story = StoryObj;

type StoryRow = Omit<CheckRowProps, "onCheck"> & { canCheck?: boolean };

function check(goalName: string, checkKey: string) {
  const goal = world.goals.find(({ name }) => name === goalName);
  const item = goal?.checks.find(({ key }) => key === checkKey);
  if (!item)
    throw new Error("A check row needs the wording and proof from its goal.");
  return { checkKey, wording: item.text, proof: item.proof };
}

function reporter(id: string) {
  const item = agent(id);
  if (!item)
    throw new Error(
      "An agent's finding needs its author and mark from the sample cast.",
    );
  const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
  return { name: item.name, tone: tones[item.tint] };
}

const unchecked = {
  ...check("Vendor payments", "C-3"),
  state: "unchecked",
  status: "Not checked",
  metadata: "Nobody has looked yet",
  canCheck: true,
} satisfies StoryRow;

const says = {
  ...check("Crew pricing page", "C-2"),
  state: "says",
  status: "Quill says it passes",
  metadata: "Quill · Nov 20",
  finding: {
    kind: "agent",
    agent: reporter("quill"),
    text: "Retired 14 old coupons; the coupon export lists none still active.",
    label: "says it passes",
  },
  canCheck: true,
} satisfies StoryRow;

const passed = {
  ...check("Vendor payments", "C-2"),
  state: "passed",
  status: "Dana checked this",
  metadata: "Dana Brooks · Nov 12",
  finding: {
    kind: "note",
    text: "The match report ties out to the bank export.",
    evidence: { label: "the match report", href: "#match-report" },
  },
} satisfies StoryRow;

const independent = {
  ...check("Crew launch webinar", "C-3"),
  state: "says",
  status: "Tide says it passes",
  metadata: "Tide, who read the webinar FAQ · Nov 21",
  finding: {
    kind: "agent",
    agent: reporter("tide"),
    text: "Read the webinar FAQ against the Crew plan sheet. Every answer matches.",
    label: "says it passes",
  },
  demoCopy: true,
  canCheck: true,
} satisfies StoryRow;

const failed = {
  ...check("Crew launch", "C-1"),
  state: "failed",
  status: "Failed",
  metadata: "Priya Nair · Nov 20",
  finding: {
    kind: "note",
    text: "Draft 1 offered phone support on Crew and promised 50 users.",
  },
} satisfies StoryRow;

const cleared = {
  ...check("Q4 customer stories", "C-2"),
  state: "cleared",
  status: "Cleared",
  metadata: "Passed Nov 17 on version 2, before the wording changed",
  finding: {
    kind: "note",
    text: "Miles checked it on version 2. It needs a new look.",
  },
  demoCopy: true,
  canCheck: true,
} satisfies StoryRow;

const viewer = {
  ...says,
  canCheck: false,
  viewerNote: "Viewers can read checks, not make them",
} satisfies StoryRow;

const pricingPassed = {
  ...check("Crew pricing page", "C-1"),
  state: "passed",
  status: "Priya checked this",
  metadata: "Priya Nair · Nov 15",
  finding: {
    kind: "note",
    text: "One rule per plan in pricing-sheet.csv.",
    evidence: { label: "pricing-sheet.csv", href: "#crew-sheet" },
  },
} satisfies StoryRow;

const pricingUnchecked = {
  ...unchecked,
  ...check("Crew pricing page", "C-3"),
} satisfies StoryRow;

const longContent = {
  ...passed,
  wording:
    "Reconcile each October invoice for Müller Gebäudetechnik und Energieberatung GmbH against the corresponding bank transfer",
  status: "Aleksandra Wiśniewska-Kowalczyk checked this independently",
  metadata: "Aleksandra Wiśniewska-Kowalczyk · Nov 21",
  proof:
    "An invoice-by-invoice comparison of the original October bank export and the complete match report with the supplier references.",
  finding: {
    kind: "note",
    text: "All transfers matched the supplier invoices in the export. Two supplier references were abbreviated in the bank records.",
    evidence: {
      label:
        "VendorPayments_Reconciliation_October_MuellerGebaeudetechnik_Reviewed.csv",
      href: "#match-report",
    },
  },
} satisfies StoryRow;

const target = { ...targetRow, canCheck: true } satisfies StoryRow;
const judgment = { ...judgmentRow, canCheck: true } satisfies StoryRow;

function ControlledRow({
  canCheck,
  onCheck,
  defaultOpen = false,
  ...row
}: StoryRow & Pick<CheckRowProps, "onCheck">) {
  const [open, setOpen] = useState(defaultOpen);
  return (
    <CheckRow
      {...row}
      open={open}
      onOpenChange={setOpen}
      onCheck={canCheck ? onCheck : undefined}
    />
  );
}

function CheckList({
  rows,
  initiallyOpen = [],
}: {
  rows: { id: string; row: StoryRow }[];
  initiallyOpen?: string[];
}) {
  const [announcement, setAnnouncement] = useState(0);
  return (
    <>
      <Card>
        {rows.map(({ id, row }) => (
          <ControlledRow
            key={id}
            {...row}
            defaultOpen={initiallyOpen.includes(id)}
            onCheck={() => {
              setAnnouncement((count) => count + 1);
            }}
          />
        ))}
      </Card>
      <VisuallyHidden role="status">
        {announcement > 0 && (
          <span key={announcement}>Opens the finding form</span>
        )}
      </VisuallyHidden>
      <div id="match-report" className={styles.evidenceTarget} tabIndex={-1}>
        October invoice match report · All vendor invoices tie out to the bank
        export.
      </div>
      <div id="pricing-sheet" className={styles.evidenceTarget} tabIndex={-1}>
        pricing-sheet.csv · Each plan has one discount rule.
      </div>
      <div id="page-load-trace" className={styles.evidenceTarget} tabIndex={-1}>
        page-load-trace.json · Median pricing page load of ten loads.
      </div>
    </>
  );
}

const collapsedRows = [
  { id: "unchecked", row: unchecked },
  { id: "says", row: says },
  { id: "passed", row: passed },
  { id: "independent", row: independent },
  { id: "failed", row: failed },
  { id: "cleared", row: cleared },
  { id: "viewer", row: viewer },
];

export const Collapsed: Story = {
  render: () => (
    <div className={styles.sheet}>
      <CheckList rows={collapsedRows} />
    </div>
  ),
};

export const Expanded: Story = {
  render: () => (
    <div className={styles.sheet}>
      <CheckList
        rows={collapsedRows.filter(({ id }) =>
          ["says", "passed", "failed"].includes(id),
        )}
        initiallyOpen={["says", "passed", "failed"]}
      />
    </div>
  ),
};

type PhoneCheck = {
  number: string;
  state: CheckPipState;
  title: string;
  line: string;
  proof?: string;
  said?: string;
};

const phoneChecks: PhoneCheck[] = [
  {
    number: "C-1",
    state: "passed",
    title: pricingPassed.wording,
    line: "Priya checked this Nov 15",
    proof: pricingPassed.proof,
    said: pricingPassed.finding.text,
  },
  {
    number: "C-2",
    state: "says",
    title: says.wording,
    line: "Quill says it passes, Nov 20",
    proof: says.proof,
    said: says.finding.text,
  },
  {
    number: "C-3",
    state: "unchecked",
    title: pricingUnchecked.wording,
    line: "Nobody has looked yet",
    proof: pricingUnchecked.proof,
  },
  {
    number: "C-4",
    state: target.state,
    title: target.wording,
    line: "Elena checked 117 ms, at most 120 ms",
    proof: target.proof,
    said: target.finding.text,
  },
  {
    number: "C-5",
    state: judgment.state,
    title: judgment.wording,
    line: "Dana decides, not decided yet",
    proof: judgment.proof,
    said: judgment.finding.text,
  },
];

const longChecks: PhoneCheck[] = [
  {
    number: "C-1",
    state: "passed",
    title: longContent.wording,
    line: "Aleksandra Wiśniewska-Kowalczyk checked this Nov 21",
    proof: longContent.proof,
    said: longContent.finding.text,
  },
  {
    number: "C-2",
    state: "unchecked",
    title: longContent.finding.evidence.label,
    line: "Nobody has looked yet",
  },
];

const rightToLeftChecks: PhoneCheck[] = [
  {
    number: "C-1",
    state: "passed",
    title: rightToLeft.titles.short,
    line: rightToLeft.quotes[1] ?? "",
    said: rightToLeft.paragraphs[0],
  },
  {
    number: "C-2",
    state: "unchecked",
    title: rightToLeft.titles.long,
    line: rightToLeft.quotes[0] ?? "",
  },
  {
    number: "C-3",
    state: "says",
    title: rightToLeft.titles.withQuote,
    line: rightToLeft.quotes[0] ?? "",
  },
];

function PhoneChecks({
  checks,
  initial,
}: {
  checks: readonly PhoneCheck[];
  initial?: string;
}) {
  const [openNumber, setOpenNumber] = useState(initial);
  const open = checks.find(({ number }) => number === openNumber);
  return (
    <PhoneStoryShell
      tab="Spaces"
      push={{ back: "Goals", title: "Crew pricing page" }}
    >
      {open ? (
        <CheckPage
          headingLevel={2}
          state={open.state}
          title={open.title}
          line={open.line}
          number={open.number}
          proof={open.proof}
          onBack={() => {
            setOpenNumber(undefined);
          }}
          action={
            <Button variant="primary" size="touch">
              Check this
            </Button>
          }
        >
          {open.said && <p dir="auto">{open.said}</p>}
        </CheckPage>
      ) : (
        <Tray>
          <TrayHeader icon={ListChecks} heading={<h2>Checks</h2>} />
          <Card>
            <ul className={styles.list}>
              {checks.map(({ number, state, title, line }) => (
                <li key={number}>
                  <CheckListRow
                    state={state}
                    title={title}
                    line={line}
                    onClick={() => {
                      setOpenNumber(number);
                    }}
                  />
                </li>
              ))}
            </ul>
          </Card>
        </Tray>
      )}
    </PhoneStoryShell>
  );
}

const phoneStory = {
  parameters: { phoneShell: true },
  globals: { viewport: { value: "phone", isRotated: false } },
} satisfies Story;

export const Phone: Story = {
  ...phoneStory,
  render: () => <PhoneChecks checks={phoneChecks} />,
  tags: ["rtl"],
};

export const PhoneCheckPage: Story = {
  ...phoneStory,
  render: () => <PhoneChecks checks={phoneChecks} initial="C-2" />,
  tags: ["rtl"],
};

export const PhoneLong: Story = {
  ...phoneStory,
  render: () => <PhoneChecks checks={longChecks} />,
  tags: ["rtl"],
};

export const PhoneRightToLeft: Story = {
  ...phoneStory,
  globals: { ...phoneStory.globals, direction: "rtl" },
  render: () => <PhoneChecks checks={rightToLeftChecks} />,
};

export const PhoneLargeText: Story = {
  ...phoneStory,
  render: () => (
    <EnlargedText>
      <PhoneChecks checks={phoneChecks} />
    </EnlargedText>
  ),
  tags: ["rtl"],
};

const kindRows = [
  { id: "pass-fail", row: pricingPassed },
  { id: "target", row: target },
  { id: "judgment", row: judgment },
];

export const CheckKinds: Story = {
  render: () => (
    <div className={styles.sheet}>
      <CheckList rows={kindRows} />
    </div>
  ),
};

export const CheckKindsExpanded: Story = {
  render: () => (
    <div className={styles.sheet}>
      <CheckList rows={kindRows} initiallyOpen={["target", "judgment"]} />
    </div>
  ),
};

export const StandInDecider: Story = {
  render: () => (
    <div className={styles.sheet}>
      <CheckList
        rows={[
          { id: "stand-in", row: { ...standInJudgmentRow, canCheck: true } },
        ]}
      />
    </div>
  ),
};

export const CheckKindsOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.phone}>
      <CheckList rows={kindRows} />
    </div>
  ),
};

export const WorstCase: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.phone}>
      <CheckList
        rows={[{ id: "long-content", row: longContent }]}
        initiallyOpen={["long-content"]}
      />
    </div>
  ),
};

export const Disabled: Story = {
  render: () => (
    <div className={styles.sheet}>
      <CheckList
        rows={[{ id: "disabled", row: { ...passed, disabled: true } }]}
      />
    </div>
  ),
};
