import type { Meta, StoryObj } from "@storybook/react-vite";
import { MessageSquare } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Card } from "../../../primitives/card";
import { Link } from "../../../primitives/link";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import {
  AnchorChipList,
  type SelectionAnchor,
  type SuggestionAnchor,
} from "./anchor-chip";
import {
  orderAnchor,
  refundsAnchor,
  refundsLatest,
  selectionAnchor,
} from "./anchor-fixtures";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import styles from "./anchor-chip-stories.module.css";

const meta = {
  title: "Product/Requests/AnchorChip",
  component: AnchorChipList,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof AnchorChipList>;

export default meta;
type Story = StoryObj;

const outdated = {
  ...refundsAnchor,
  id: "refunds-batch-3-outdated-reference",
  latestVersion: refundsLatest,
};
const deleted = { ...orderAnchor, deleted: true };
const longFile = {
  ...refundsAnchor,
  id: "refunds-batch-3-final-v99",
  objectId: "file:refunds-batch-3-final",
  title:
    "Überweisung an Müller GmbH 請求書の確認 refunds-batch-3-final-reviewed.csv",
  version: { id: "file-version:refunds-batch-3-final:100", label: "v99+" },
};
const oldQuote = { ...selectionAnchor, latestVersion: refundsLatest };
const longQuote = {
  ...selectionAnchor,
  id: "selection:refunds-batch-3:unmatched-payment",
  textStyle: "prose",
  text: "Überweisung an Müller GmbH über $1,240,000.00 wurde nicht zugeordnet, bitte zuerst prüfen. 請求書の確認 steht noch aus, und die 99+ Zahlungen davor sind bereits abgeglichen worden.",
} as const satisfies SelectionAnchor;
const initialAnchors = [orderAnchor, refundsAnchor, selectionAnchor];
const phoneAnchors = [orderAnchor, refundsAnchor, outdated];

function SampleTray({
  caption,
  heading = "Anchor",
  children,
}: {
  caption: string;
  heading?: string;
  children: ReactNode;
}) {
  return (
    <div className={styles.sample}>
      <p className={styles.caption}>{caption}</p>
      <Tray>
        <TrayHeader heading={<h2>{heading}</h2>} icon={MessageSquare} />
        <Card>{children}</Card>
      </Tray>
    </div>
  );
}

function ChipSample({
  anchor,
  caption,
  disabled,
}: {
  anchor: SuggestionAnchor;
  caption: string;
  disabled?: boolean;
}) {
  const [selected, setSelected] = useState(true);
  const fallback = useRef<HTMLDivElement>(null);
  return (
    <SampleTray caption={caption}>
      <div className={styles.chipSample} ref={fallback} tabIndex={-1}>
        <AnchorChipList
          anchors={selected ? [anchor] : []}
          onRemove={() => {
            setSelected(false);
          }}
          disabled={disabled}
          focusFallback={() => fallback.current?.focus({ preventScroll: true })}
        />
      </div>
    </SampleTray>
  );
}

function QuoteSample({
  anchor,
  caption,
}: {
  anchor: SelectionAnchor;
  caption: string;
}) {
  const [selected, setSelected] = useState(true);
  const fallback = useRef<HTMLDivElement>(null);
  return (
    <SampleTray caption={caption} heading="Suggest to Harbor">
      <div ref={fallback} tabIndex={-1}>
        <AnchorChipList
          variant="quote"
          anchors={selected ? [anchor] : []}
          onRemove={() => {
            setSelected(false);
          }}
          focusFallback={() => fallback.current?.focus({ preventScroll: true })}
        />
      </div>
    </SampleTray>
  );
}

function SuggestionField({
  anchors,
  onRemove,
  phone = false,
}: {
  anchors: readonly SuggestionAnchor[];
  onRemove: (id: string) => void;
  phone?: boolean;
}) {
  const field = useRef<HTMLInputElement>(null);
  return (
    <div className={styles.field} data-size={phone ? "phone" : "regular"}>
      <AnchorChipList
        className={styles.fieldList}
        anchors={anchors}
        onRemove={onRemove}
        size={phone ? "phone" : "regular"}
        focusFallback={() => field.current?.focus({ preventScroll: true })}
      />
      <input
        ref={field}
        className={styles.input}
        aria-label="Your suggestion"
        placeholder="Tell Harbor what to do about these"
      />
    </div>
  );
}

function ChipExamples() {
  const [anchors, setAnchors] =
    useState<readonly SuggestionAnchor[]>(initialAnchors);
  const [resetCount, setResetCount] = useState(0);
  const focusOnRestore = useRef(false);
  const live = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    if (!focusOnRestore.current || anchors.length === 0) return;
    focusOnRestore.current = false;
    live.current?.querySelector("button")?.focus({ preventScroll: true });
  }, [anchors]);

  return (
    <main className={styles.stage}>
      <VisuallyHidden render={<h1 />}>Anchor chips</VisuallyHidden>
      <Link
        className={styles.reset}
        render={<button type="button" />}
        onClick={() => {
          setAnchors(initialAnchors);
          setResetCount((count) => count + 1);
        }}
      >
        Reset demo
      </Link>
      <div className={styles.grid}>
        <SampleTray
          caption="Live: remove an anchor with its x"
          heading="Suggest to Harbor"
        >
          <div ref={live} className={styles.live}>
            <SuggestionField
              anchors={anchors}
              onRemove={(id) => {
                setAnchors((items) => items.filter((item) => item.id !== id));
              }}
            />
            {anchors.length === 0 && (
              <p className={styles.empty}>
                No anchor. Harbor gets it without one.
                <Link
                  render={<button type="button" />}
                  onClick={() => {
                    focusOnRestore.current = true;
                    setAnchors(initialAnchors);
                  }}
                >
                  Add back
                </Link>
              </p>
            )}
          </div>
        </SampleTray>
        <ChipSample
          key={`record:${String(resetCount)}`}
          caption="A record"
          anchor={orderAnchor}
        />
        <ChipSample
          key={`file:${String(resetCount)}`}
          caption="A file version"
          anchor={refundsAnchor}
        />
        <ChipSample
          key={`selection:${String(resetCount)}`}
          caption="A text selection, quoted"
          anchor={selectionAnchor}
        />
        <ChipSample
          key={`outdated:${String(resetCount)}`}
          caption="Outdated: the file moved on"
          anchor={outdated}
        />
        <ChipSample
          key={`deleted:${String(resetCount)}`}
          caption="Deleted: still visible, marked"
          anchor={deleted}
        />
        <ChipSample
          key={`worst:${String(resetCount)}`}
          caption="Worst case: a long name, a version past 99"
          anchor={longFile}
        />
      </div>
    </main>
  );
}

function PhoneExample() {
  const [anchors, setAnchors] =
    useState<readonly SuggestionAnchor[]>(phoneAnchors);
  return (
    <>
      <VisuallyHidden render={<h1 />}>Anchor chips on a phone</VisuallyHidden>
      <Card size="tight">
        <SuggestionField
          anchors={anchors}
          onRemove={(id) => {
            setAnchors((items) => items.filter((item) => item.id !== id));
          }}
          phone
        />
      </Card>
    </>
  );
}

export const Chips: Story = { render: () => <ChipExamples /> };

export const QuotedLines: Story = {
  render: () => (
    <main className={styles.stage}>
      <VisuallyHidden render={<h1 />}>Quoted selections</VisuallyHidden>
      <div className={styles.grid}>
        <QuoteSample caption="A selection" anchor={selectionAnchor} />
        <QuoteSample caption="Outdated" anchor={oldQuote} />
        <QuoteSample
          caption="Worst case: three lines, then cut"
          anchor={longQuote}
        />
      </div>
    </main>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell space="research" section="Tasks">
      <PhoneExample />
    </PhoneStoryShell>
  ),
};

export const WorstCase: Story = {
  render: () => (
    <main className={styles.stage}>
      <VisuallyHidden render={<h1 />}>
        Long anchor names and excerpts
      </VisuallyHidden>
      <div className={styles.grid}>
        <ChipSample
          caption="Worst case: a long name, a version past 99"
          anchor={longFile}
        />
        <QuoteSample
          caption="Worst case: three lines, then cut"
          anchor={longQuote}
        />
      </div>
    </main>
  ),
};

export const Disabled: Story = {
  render: () => (
    <main className={styles.stage}>
      <VisuallyHidden render={<h1 />}>Disabled anchor chips</VisuallyHidden>
      <div className={styles.grid}>
        <ChipSample
          caption="Outdated: the file moved on"
          anchor={outdated}
          disabled
        />
      </div>
    </main>
  ),
};
