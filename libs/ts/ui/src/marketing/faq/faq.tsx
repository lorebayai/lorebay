import type { PartProps } from "@ui-sdk/react/primitive";
import { useId, type ReactNode } from "react";
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  AccordionTrigger,
} from "../../primitives/accordion";
import { Section, SectionHeading } from "../section";
import styles from "./faq.module.css";

export type FaqItem = {
  id: string;
  question: string;
  answer: ReactNode;
};

export type FaqProps = Omit<PartProps<"section">, "title" | "children"> & {
  eyebrow?: string;
  title: ReactNode;
  description?: ReactNode;
  items: readonly FaqItem[];
  defaultOpen?: readonly string[];
};

export function Faq({
  eyebrow,
  title,
  description,
  items,
  defaultOpen,
  ...props
}: FaqProps) {
  const titleId = useId();

  return (
    <Section {...props} titleId={titleId}>
      <SectionHeading
        id={titleId}
        eyebrow={eyebrow}
        title={title}
        description={description}
      />
      <div className={styles.questions}>
        <Accordion
          multiple
          hiddenUntilFound
          defaultValue={defaultOpen && [...defaultOpen]}
        >
          {items.map(({ id, question, answer }) => (
            <AccordionItem key={id} value={id}>
              <AccordionHeader>
                <AccordionTrigger>{question}</AccordionTrigger>
              </AccordionHeader>
              <AccordionPanel className={styles.answer}>
                {answer}
              </AccordionPanel>
            </AccordionItem>
          ))}
        </Accordion>
      </div>
    </Section>
  );
}
