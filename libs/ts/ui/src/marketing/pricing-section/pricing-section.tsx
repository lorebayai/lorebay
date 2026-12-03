import type { PartProps } from "@ui-sdk/react/primitive";
import { useId, type ReactNode } from "react";
import { Section, SectionHeading } from "../section";
import styles from "./pricing-section.module.css";

export type PricingSectionProps = Omit<
  PartProps<"section">,
  "title" | "children"
> & {
  eyebrow?: string;
  title: ReactNode;
  description?: ReactNode;
  controls?: ReactNode;
  footnote?: ReactNode;
  cards: ReactNode;
};

export function PricingSection({
  eyebrow,
  title,
  description,
  controls,
  footnote,
  cards,
  ...props
}: PricingSectionProps) {
  const titleId = useId();
  const hasControls = controls != null && typeof controls !== "boolean";
  const hasFootnote = footnote != null && typeof footnote !== "boolean";

  return (
    <Section {...props} titleId={titleId}>
      <SectionHeading
        id={titleId}
        eyebrow={eyebrow}
        title={title}
        description={description}
      />
      {hasControls && <div className={styles.controls}>{controls}</div>}
      <div className={styles.cards}>{cards}</div>
      {hasFootnote && <div className={styles.footnote}>{footnote}</div>}
    </Section>
  );
}
