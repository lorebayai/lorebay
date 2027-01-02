import { ChevronLeft, UserRound, X } from "lucide-react";
import {
  useEffect,
  useRef,
  useState,
  type ComponentType,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import { Spinner } from "../../primitives/spinner";
import {
  createToaster,
  Toast,
  ToastRegion,
  ToastTitle,
} from "../../primitives/toast";
import { MarkdownEditor } from "./markdown-editor";
import type { MarkdownEditorEntry } from "./entry-picker";
import styles from "./markdown-editor-stories.module.css";

const draft = `## How much we give back

When the customer keeps the item, refund part of the order:

- **Small flaw**, like a scuffed box: 20% back.
- **Missing part**: the part's price, or 30%.
- **Wrong size or color**: 50% back.

Anything over the cap in [Refund caps](entry:refund-caps) needs a lead.`;

export const longTitle =
  "Refunds for partner orders shipped outside the EU before the holiday cutoff";
export const worstDraft = `## Partner orders shipped outside the EU before the holiday cutoff, and who signs each refund off

Send the refund to https://partners.rowanfield.example/orders/eu/holiday-cutoff-2026/shipped-outside-eu/refund-requested?sort=oldest and copy aleksandra.wisniewska-kowalczyk@northwind-industries.example.com.

- **Northwind Industries Holdings International**: Dana signs every refund up to $9,999.99.
- [${longTitle}, archived](entry:refunds-partner-orders-archived)`;

const entries: MarkdownEditorEntry[] = [
  {
    name: "Refund policy",
    slug: "refund-policy",
    path: "Policies",
    href: "/spaces/ops/knowledge/policies/refund-policy",
  },
  {
    name: "Returns window",
    slug: "returns-window",
    path: "Policies",
    href: "/spaces/research/knowledge/policies/returns-window",
  },
  {
    name: "Escalations",
    slug: "escalations",
    path: "Policies",
    href: "/spaces/research/knowledge/policies/escalations",
  },
  {
    name: "Vendor holds",
    slug: "vendor-holds",
    path: "Policies",
    href: "/spaces/research/knowledge/policies/vendor-holds",
  },
  {
    name: "Refund caps",
    slug: "refund-caps",
    path: "Policies › Refunds",
    href: "/spaces/research/knowledge/policies/refunds/refund-caps",
  },
  {
    name: "Partial refunds",
    slug: "partial-refunds",
    path: "Policies › Refunds",
    href: "/spaces/research/knowledge/policies/refunds/partial-refunds",
  },
];

const worstEntries: MarkdownEditorEntry[] = [
  {
    name: longTitle,
    slug: "refunds-partner-orders",
    path: "Policies › Refunds",
    href: "/spaces/research/knowledge/policies/refunds/refunds-partner-orders",
  },
  ...entries,
];

export function EntryEditorStory({
  initial = draft,
  title = "Edit Partial refunds",
  mode = "formatted",
  lead = false,
  phone = false,
  worst = false,
  pending = false,
  readOnly = false,
  required = false,
  phoneFrame: PhoneFrame,
}: {
  initial?: string;
  title?: string;
  mode?: "formatted" | "markdown";
  lead?: boolean;
  phone?: boolean;
  worst?: boolean;
  pending?: boolean;
  readOnly?: boolean;
  required?: boolean;
  phoneFrame?: ComponentType<{ children: ReactNode; onBack: () => void }>;
}) {
  const [value, setValue] = useState(initial);
  const [version, setVersion] = useState(0);
  const [saving, setSaving] = useState(pending);
  const [toaster] = useState(() => createToaster());
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(
    () => () => {
      clearTimeout(timer.current);
    },
    [],
  );

  function cancel() {
    clearTimeout(timer.current);
    setSaving(false);
    setValue(initial);
    setVersion((current) => current + 1);
  }

  function submit() {
    setSaving(true);
    timer.current = setTimeout(() => {
      setSaving(false);
      toaster(
        lead
          ? "Saved. Agents read this version now."
          : "Change sent for review",
        { duration: 10_000 },
      );
    }, 700);
  }

  const editor = (
    <>
      <header className={styles.title}>
        <h2>{title}</h2>
        {!phone && <IconButton icon={X} label="Close" onClick={cancel} />}
      </header>
      <div className={styles.editBody}>
        <MarkdownEditor
          key={version}
          entries={worst ? worstEntries : entries}
          placeholder={
            initial
              ? "What should people and agents know about partial refunds?"
              : "What should people and agents know about it?"
          }
          defaultMode={version ? "formatted" : mode}
          value={value}
          onValueChange={setValue}
          readOnly={readOnly}
          required={required}
        />
        {!lead && (
          <p className={styles.contributor}>
            <Icon icon={UserRound} />
            <span>
              You're a Contributor, so someone reviews this change first.
            </span>
          </p>
        )}
      </div>
      <div className={styles.actions} data-lead={lead || undefined}>
        <Button onClick={cancel}>Cancel</Button>
        <Button
          variant="primary"
          disabled={saving || readOnly}
          focusableWhenDisabled={saving}
          aria-busy={saving || undefined}
          onClick={submit}
        >
          {saving && <Spinner className={styles.saving} />}
          {saving ? (lead ? "Saving" : "Submitting") : lead ? "Save" : "Submit"}
        </Button>
      </div>
    </>
  );

  return (
    <div className={styles.stage}>
      {phone ? (
        PhoneFrame ? (
          <PhoneFrame onBack={cancel}>
            <div className={styles.phoneEditor}>{editor}</div>
          </PhoneFrame>
        ) : (
          <Card className={styles.phonePanel}>
            <Button
              className={styles.patternBack}
              variant="ghost"
              leadingIcon={ChevronLeft}
              onClick={cancel}
            >
              Partial refunds
            </Button>
            <div className={styles.phoneEditor}>{editor}</div>
          </Card>
        )
      ) : (
        <Card className={styles.panel}>{editor}</Card>
      )}
      <ToastRegion toaster={toaster} variant={phone ? "phone" : undefined}>
        {() => (
          <Toast>
            <ToastTitle />
          </Toast>
        )}
      </ToastRegion>
    </div>
  );
}
