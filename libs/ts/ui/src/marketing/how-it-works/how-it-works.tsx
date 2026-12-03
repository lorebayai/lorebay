import type { PartProps } from "@ui-sdk/react/primitive";
import { useId, type ReactNode } from "react";
import { Section, SectionHeading } from "../section";
import { Sequence } from "../sequence";
import styles from "./how-it-works.module.css";

export type HowItWorksStep = {
  id: string;
  title: string;
  description?: ReactNode;
  visual?: ReactNode;
};

export type HowItWorksProps = Omit<
  PartProps<"section">,
  "title" | "children"
> & {
  eyebrow?: string;
  title: ReactNode;
  description?: ReactNode;
  steps: readonly HowItWorksStep[];
};

export function HowItWorks({
  eyebrow,
  title,
  description,
  steps,
  ...props
}: HowItWorksProps) {
  const titleId = useId();

  return (
    <Section {...props} titleId={titleId}>
      <SectionHeading
        id={titleId}
        eyebrow={eyebrow}
        title={title}
        description={description}
      />
      <Sequence render={<ol role="list" className={styles.steps} />}>
        {steps.map(({ id, title, description, visual }, index) => (
          <li className={styles.step} key={id}>
            {visual != null && typeof visual !== "boolean" && (
              <div className={styles.visual}>{visual}</div>
            )}
            <span aria-hidden="true" className={styles.number}>
              {index + 1}
            </span>
            <h3 className={styles.title}>{title}</h3>
            {description != null && typeof description !== "boolean" && (
              <div className={styles.description}>{description}</div>
            )}
          </li>
        ))}
      </Sequence>
    </Section>
  );
}
