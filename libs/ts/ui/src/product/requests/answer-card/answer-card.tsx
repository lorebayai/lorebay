"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ArrowRight, Clock, FileText } from "lucide-react";
import { useId, useRef, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { isolateValues, LtrValue } from "../../../primitives/ltr-value";
import { Tag } from "../../../primitives/tag";
import { partClassName } from "../../../styles/part-class-name";
import { AgentQuote, type CompactQuoteProps } from "../../shared/agent-quote";
import { ObjectRef } from "../../shared/object-ref";
import {
  ProvenanceLine,
  type ProvenanceSegment,
} from "../../shared/provenance-line";
import {
  AnswerOptions,
  type AnswerOption,
  type AnswerOptionsInitialState,
  type AnswerOptionsProps,
  type AnswerPick,
} from "../answer-options";
import { RequestChip } from "../request-chip";
import styles from "./answer-card.module.css";

type RequestAsker = Extract<ProvenanceSegment, { kind: "agent" }>;

type RequestContext = {
  id: string;
  asker: Omit<RequestAsker, "kind"> & {
    kind?: "agent" | "person";
    tint?: 1 | 2 | 3;
  };
  question: string;
  age: string;
  space: string;
  target?: { objectKey: string; title: string; href: string };
  blocking?: boolean;
};

type Facts = { why?: string; meanwhile?: string; fallback?: string };

type RequestApproval = {
  amount: string;
  payee: string;
  period: string;
  attachment?: { name: string; size: string; href: string };
};

type RequestReview = {
  title: string;
  summary: string;
  rules: readonly { text: string; added?: boolean }[];
  replaces: string;
};

type RequestProposal = {
  previousDeadline: string;
  newDeadline: string;
  check?: { objectKey: string; title: string };
  rationale?: Pick<CompactQuoteProps, "agent" | "text">;
  href: string;
};

export type AnswerCardRequest = RequestContext &
  (
    | ({ kind: "Question" } & Facts)
    | { kind: "Approval"; approval?: RequestApproval }
    | { kind: "Review"; review?: RequestReview }
    | { kind: "Goal decision"; proposal: RequestProposal }
  );

export type AnswerCardOptions = {
  options: readonly AnswerOption[];
  disabled?: boolean;
  showKeys?: boolean;
  initialState?: AnswerOptionsInitialState;
  alreadyAnswered?: AnswerOptionsProps["alreadyAnswered"];
  labels?: AnswerOptionsProps["labels"];
} & (
  | { onPick?: never; onRecord?: (pick: AnswerPick) => void }
  | { onPick: (pick: AnswerPick) => void; onRecord?: never }
);

export type AnswerCardLabels = {
  why: string;
  meanwhile: string;
  deadline: string;
  checks: string;
  newRule: string;
  addsCheck: string;
  rationale: string;
  approvalTerms: (payee: string, period: string) => string;
  openProposal: string;
  proposalHint: (previousDeadline: string) => string;
};

export type AnswerCardProps = Omit<PartProps<"article">, "children"> & {
  request: AnswerCardRequest;
  answerOptions?: AnswerCardOptions;
  /** Supplies a decision rail owned by the surrounding inbox or proposal. */
  decision?: ReactNode;
  /** Replaces the goal decision summary with the host's proposal detail. */
  proposalDetail?: ReactNode;
  /** Replaces the review evidence with the host's result preview. */
  reviewDetail?: ReactNode;
  labels?: Partial<AnswerCardLabels>;
};

function Target({ space, target }: Pick<RequestContext, "space" | "target">) {
  return (
    <span className={styles.target}>
      <bdi>{space}</bdi>
      {target && (
        <>
          {" · "}
          <bdi>
            <ObjectRef
              {...target}
              variant="key"
              className={styles.targetLink}
            />
          </bdi>
        </>
      )}
    </span>
  );
}

function Fact({
  label,
  deadline,
  quote,
  children,
}: {
  label: string;
  deadline?: boolean;
  quote?: string;
  children?: ReactNode;
}) {
  return (
    <div>
      <dt>
        {deadline && <Icon icon={Clock} className={styles.smallIcon} />}
        {label}
      </dt>
      {quote ? (
        <dd dir="auto">
          “<bdi>{isolateValues(quote)}</bdi>”
        </dd>
      ) : (
        <dd>{children}</dd>
      )}
    </div>
  );
}

function ReviewEvidence({
  review,
  labels,
}: {
  review: RequestReview;
  labels: AnswerCardLabels;
}) {
  return (
    <figure className={styles.evidence}>
      <figcaption>
        <span className={styles.evidenceTitle}>
          <Icon icon={FileText} className={styles.smallIcon} />
          <bdi>{isolateValues(review.title)}</bdi>
        </span>
        <span className={styles.meta}>
          <bdi>{isolateValues(review.summary)}</bdi>
        </span>
      </figcaption>
      <ol role="list" className={styles.rules}>
        {review.rules.map(({ text, added }, index) => (
          <li key={index} data-added={added || undefined}>
            <span aria-hidden="true">{index + 1}</span>
            <span dir="auto">{isolateValues(text)}</span>
            {added && <Tag>{labels.newRule}</Tag>}
          </li>
        ))}
      </ol>
      <p className={styles.meta} dir="auto">
        {isolateValues(review.replaces)}
      </p>
    </figure>
  );
}

function Details({
  request,
  proposalDetail,
  reviewDetail,
  labels,
}: Pick<AnswerCardProps, "request" | "proposalDetail" | "reviewDetail"> & {
  labels: AnswerCardLabels;
}) {
  switch (request.kind) {
    case "Question":
      return (
        (request.why || request.meanwhile || request.fallback) && (
          <dl className={styles.facts}>
            {request.why && <Fact label={labels.why} quote={request.why} />}
            {request.meanwhile && (
              <Fact label={labels.meanwhile} quote={request.meanwhile} />
            )}
            {request.fallback && (
              <Fact label={labels.deadline} quote={request.fallback} deadline />
            )}
          </dl>
        )
      );
    case "Approval":
      if (!request.approval) return null;
      const { amount, payee, period, attachment } = request.approval;
      return (
        <>
          <div className={styles.amount}>
            <strong>
              <LtrValue>{amount}</LtrValue>
            </strong>
            <span dir="auto">{labels.approvalTerms(payee, period)}</span>
          </div>
          {attachment && (
            <a className={styles.attachment} href={attachment.href}>
              <Icon icon={FileText} />
              <span>
                <LtrValue>{attachment.name}</LtrValue>
              </span>
              <span className={styles.meta}>
                <LtrValue>{attachment.size}</LtrValue>
              </span>
            </a>
          )}
        </>
      );
    case "Review":
      if (reviewDetail !== undefined) return reviewDetail;
      return (
        request.review && (
          <ReviewEvidence review={request.review} labels={labels} />
        )
      );
    case "Goal decision":
      if (proposalDetail !== undefined) return proposalDetail;
      const { previousDeadline, newDeadline, check, rationale } =
        request.proposal;
      return (
        <>
          <dl className={styles.facts}>
            <Fact label={labels.deadline}>
              <s>
                <bdi>{previousDeadline}</bdi>
              </s>{" "}
              <strong>
                <bdi>{newDeadline}</bdi>
              </strong>
            </Fact>
            {check && (
              <Fact label={labels.checks}>
                <Tag>{labels.addsCheck}</Tag>{" "}
                <LtrValue className={styles.checkKey}>
                  {check.objectKey}
                </LtrValue>{" "}
                <bdi>{isolateValues(check.title)}</bdi>
              </Fact>
            )}
          </dl>
          {rationale && <AgentQuote {...rationale} label={labels.rationale} />}
        </>
      );
  }
}

export function hasDecision({
  request,
  answerOptions,
  decision,
}: Pick<AnswerCardProps, "request" | "answerOptions" | "decision">) {
  return (
    decision != null ||
    answerOptions !== undefined ||
    request.kind === "Goal decision"
  );
}

export function AnswerCard(props: AnswerCardProps) {
  return <AnswerCardContent {...props} />;
}

type DecisionOutlet = {
  element: HTMLDivElement | null;
  shortcutScope: RefObject<HTMLElement | null>;
};

export function AnswerCardContent({
  request,
  answerOptions,
  decision,
  proposalDetail,
  reviewDetail,
  labels: labelOverrides,
  render,
  className,
  decisionOutlet,
  ...props
}: AnswerCardProps & { decisionOutlet?: DecisionOutlet }) {
  const t = useTranslations();
  const labels: AnswerCardLabels = {
    why: t("ui.compositions.answerCard.why"),
    meanwhile: t("ui.compositions.answerCard.meanwhile"),
    deadline: t("ui.compositions.answerCard.deadline"),
    checks: t("ui.compositions.answerCard.checks"),
    newRule: t("ui.compositions.answerCard.newRule"),
    addsCheck: t("ui.compositions.answerCard.addsCheck"),
    rationale: t("ui.compositions.answerCard.rationale"),
    approvalTerms: (payee, period) =>
      t("ui.compositions.answerCard.approvalTerms", { payee, period }),
    openProposal: t("ui.compositions.answerCard.openProposal"),
    proposalHint: (previousDeadline) =>
      t("ui.compositions.answerCard.proposalHint", { previousDeadline }),
    ...labelOverrides,
  };
  const scope = useRef<HTMLDivElement>(null);
  const heading = useId();
  const target = <Target space={request.space} target={request.target} />;
  const actions =
    decision != null && !answerOptions?.alreadyAnswered ? (
      decision
    ) : answerOptions ? (
      <AnswerOptions
        {...answerOptions}
        key={request.id}
        asker={request.asker}
        scopeRef={decisionOutlet?.shortcutScope ?? scope}
        variant="stacked"
      />
    ) : request.kind === "Goal decision" ? (
      <>
        <Button
          variant="primary"
          size="touch"
          trailingIcon={ArrowRight}
          className={styles.proposal}
          render={<a href={request.proposal.href} />}
        >
          {labels.openProposal}
        </Button>
        <p className={styles.meta}>
          {labels.proposalHint(request.proposal.previousDeadline)}
        </p>
      </>
    ) : null;
  const question = (
    <h2
      className={styles.question}
      data-long={request.question.length > 80 || undefined}
      id={heading}
      dir="auto"
    >
      <bdi>{isolateValues(request.question)}</bdi>
    </h2>
  );
  const actionContent = actions != null && (
    <div className={styles.actionContent}>{actions}</div>
  );

  return renderElement(
    "article",
    mergeProps(
      {
        className: partClassName(styles.root, className),
        "aria-labelledby": heading,
        children: (
          <div ref={scope} className={styles.content}>
            <header className={styles.header}>
              <RequestChip kind={request.kind} blocking={request.blocking} />
              <span className={styles.age}>
                <bdi>{request.age}</bdi>
              </span>
            </header>
            <div className={styles.attribution}>
              {target}
              <ProvenanceLine
                segments={[
                  request.asker.kind === "person"
                    ? {
                        kind: "text",
                        text: (
                          <strong>
                            <bdi>{request.asker.name}</bdi>
                          </strong>
                        ),
                      }
                    : { ...request.asker, kind: "agent" },
                ]}
              />
            </div>
            {question}
            <Details
              request={request}
              proposalDetail={proposalDetail}
              reviewDetail={reviewDetail}
              labels={labels}
            />
            {decisionOutlet?.element && actionContent
              ? createPortal(actionContent, decisionOutlet.element)
              : null}
            {!decisionOutlet && actionContent && (
              <div className={styles.actions}>{actionContent}</div>
            )}
          </div>
        ),
      },
      props,
    ),
    render,
  );
}
