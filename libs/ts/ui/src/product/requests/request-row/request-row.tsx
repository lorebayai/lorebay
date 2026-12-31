"use client";

import { personInitials } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { MouseEvent, ReactNode } from "react";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { isolateValues, LtrValue } from "../../../primitives/ltr-value";
import { StateChip } from "../../../primitives/state-chip";
import { Tile, type TileProps } from "../../../primitives/tile";
import { partClassName } from "../../../styles/part-class-name";
import { HarnessLogo, type HarnessLogoProps } from "../../agents/harness-logo";
import { ObjectRef, type ObjectRefProps } from "../../shared/object-ref";
import { ProvenanceLine } from "../../shared/provenance-line";
import { RequestChip, type RequestKind } from "../request-chip";
import { useQuestionPreview } from "./use-question-preview";
import styles from "./request-row.module.css";

export type RequestRowAsker = {
  name: string;
  letter?: string;
  tone?: TileProps["tone"];
  harness?: HarnessLogoProps["harness"];
  provenance?: HarnessLogoProps["provenance"];
  forName?: string;
};

export type RequestRowData = {
  kind: RequestKind;
  question: string;
  space: string;
  age: string;
  asker?: RequestRowAsker;
  target?: Omit<Extract<ObjectRefProps, { href: string }>, "variant" | "space">;
  blocking?: boolean;
  figure?: string;
  meanwhile?: string;
};

export type RequestRowProps = Omit<PartProps<"div">, "children"> & {
  request: RequestRowData;
  variant?: "home" | "inbox" | "phone";
  /** A function receives whether the compact question still needs to be expanded. */
  actions?: ReactNode | ((disabled: boolean) => ReactNode);
  result?: ReactNode;
  /** Keeps the two Home slots mounted for a transition between them. */
  showResult?: boolean;
  animateResult?: boolean;
  provenance?: ReactNode;
  onOpen?: (event: MouseEvent<HTMLElement>) => void;
  /** Use push when Open advances to another view in the same window. */
  openPresentation?: "dialog" | "push";
  onNotMe?: (event: MouseEvent<HTMLElement>) => void;
  open?: boolean;
  dimmed?: boolean;
  compact?: boolean;
  /** Folds a Home row while keeping its content mounted for the transition. */
  collapsed?: boolean;
  labels?: Partial<RequestRowLabels>;
};

export type RequestRowLabels = {
  open: string;
  notMe: string;
  blocking: string;
  more: string;
  moreLabel: string;
};

export function RequestRow({
  request,
  variant = "home",
  actions,
  result,
  showResult,
  animateResult,
  provenance,
  onOpen,
  openPresentation = "dialog",
  onNotMe,
  open,
  dimmed,
  compact = false,
  collapsed = false,
  labels: labelOverrides,
  render,
  className,
  ...props
}: RequestRowProps) {
  const t = useTranslations();
  const labels: RequestRowLabels = {
    open: t("ui.compositions.requestRow.open"),
    notMe: t("ui.compositions.requestRow.notMe"),
    blocking: t("ui.compositions.requestRow.blocking"),
    more: t("ui.compositions.requestRow.more"),
    moreLabel: t("ui.compositions.requestRow.moreLabel"),
    ...labelOverrides,
  };
  const {
    kind,
    question,
    space,
    age,
    asker,
    target,
    blocking,
    figure,
    meanwhile,
  } = request;
  const isHome = variant === "home";
  const isPhone = variant === "phone";
  const resultShown = showResult ?? result != null;
  const { measure, preview, expand, firstAction } = useQuestionPreview(
    question,
    compact && isHome && !resultShown,
    labels.more,
  );
  const actionContent =
    typeof actions === "function" ? actions(preview != null) : actions;
  const shortAge = age.replace(/\s/g, "");
  const openButton = onOpen && (
    <Button
      aria-haspopup={openPresentation === "dialog" ? "dialog" : undefined}
      data-request-open
      aria-expanded={open}
      className={isPhone ? styles.phoneOpen : undefined}
      onClick={onOpen}
      size={isPhone ? "touch" : isHome ? "md" : "sm"}
      variant={
        !isHome && !isPhone && kind !== "Question" ? "primary" : "secondary"
      }
    >
      {labels.open}
    </Button>
  );
  const byline =
    provenance ??
    (asker && (
      <ProvenanceLine
        segments={[
          {
            kind: "agent",
            name: asker.name,
            forName: asker.forName,
            harness:
              asker.harness || asker.provenance
                ? { harness: asker.harness, provenance: asker.provenance }
                : undefined,
          },
        ]}
      />
    ));
  const reference = target ? (
    <span className={styles.reference}>
      <bdi>{space}</bdi> ·{" "}
      <bdi>
        <ObjectRef
          {...target}
          className={partClassName(styles.targetLink, target.className)}
          variant="key"
        />
      </bdi>
    </span>
  ) : (
    <span className={styles.meta}>{space}</span>
  );
  const tags = <RequestChip kind={kind} blocking={blocking} />;
  const quote = (
    <p className={styles.quote} dir="auto">
      “<bdi>{isolateValues(question)}</bdi>”
    </p>
  );
  const interim = meanwhile && (
    <p className={styles.meta} dir="auto">
      {t.rich("ui.compositions.requestRow.meanwhile", {
        text: () => isolateValues(meanwhile),
        v: (value) => <bdi>{value}</bdi>,
      })}
    </p>
  );
  const amount = figure && (
    <span className={styles.amount}>
      <LtrValue>{figure}</LtrValue>
    </span>
  );

  let content: ReactNode;
  if (isHome) {
    const home = (
      <div
        className={styles.home}
        data-long-figure={figure && figure.length > 8 ? "" : undefined}
        data-inactive={resultShown || undefined}
        inert={resultShown || undefined}
      >
        {asker && (
          <Tile
            letter={asker.letter ?? personInitials(asker.name, 1)}
            tone={asker.tone}
          />
        )}
        <div className={styles.homeBody}>
          <div className={styles.meta}>
            <bdi>
              {asker && (
                <>
                  <b>
                    <bdi>{asker.name}</bdi>
                  </b>{" "}
                </>
              )}
              {asker && (asker.harness || asker.provenance) && (
                <>
                  <HarnessLogo
                    className={styles.harness}
                    harness={asker.harness}
                    provenance={asker.provenance}
                    namedBy={asker.name}
                  />{" "}
                </>
              )}
              <RequestChip variant="meta" kind={kind} />
            </bdi>
            <span className={styles.homeSpace}>
              {" "}
              · <bdi>{space}</bdi>
            </span>
            {blocking && (
              <StateChip tone="risk" className={styles.blocking}>
                {labels.blocking}
              </StateChip>
            )}
            <span className={styles.ageInline}>
              {" "}
              · <bdi>{shortAge}</bdi>
            </span>
          </div>
          <p className={styles.question} dir="auto">
            {isolateValues(preview ?? question)}
            {preview != null && (
              <>
                …{" "}
                <button
                  type="button"
                  aria-label={labels.moreLabel}
                  className={styles.more}
                  onClick={expand}
                >
                  {labels.more}
                </button>
              </>
            )}
            {compact && (
              <span
                className={styles.measure}
                aria-hidden="true"
                ref={measure}
              />
            )}
          </p>
          {preview != null && (
            <p className={styles.meta}>
              {t("ui.compositions.requestRow.readInFull")}
            </p>
          )}
        </div>
        <span className={styles.amount} aria-hidden={!figure || undefined}>
          {figure && <LtrValue>{figure}</LtrValue>}
        </span>
        <span className={styles.homeAge}>
          <bdi>{shortAge}</bdi>
        </span>
        {(actionContent || openButton) && (
          <div className={styles.homeActions} ref={firstAction}>
            {actionContent}
            {openButton}
          </div>
        )}
      </div>
    );
    const outcome = (
      <div
        className={styles.homeResult}
        data-inactive={!resultShown || undefined}
        inert={!resultShown || undefined}
      >
        {result}
      </div>
    );
    content =
      showResult === undefined ? (
        resultShown ? (
          outcome
        ) : (
          home
        )
      ) : (
        <div
          className={styles.homeLayers}
          data-crossfade={animateResult || undefined}
        >
          {home}
          {outcome}
        </div>
      );
  } else if (isPhone) {
    content = (
      <Card className={styles.phone} size="tight">
        <div className={styles.head}>
          {tags}
          <span className={styles.age}>
            <bdi>{age}</bdi>
          </span>
        </div>
        {quote}
        <div className={styles.phoneMeta}>
          {reference}
          {byline}
          {interim}
        </div>
        {result ?? actionContent ?? openButton}
      </Card>
    );
  } else {
    content = (
      <div className={styles.inbox}>
        <div className={styles.head}>
          {tags}
          {reference}
          <span className={styles.age}>
            <bdi>{age}</bdi>
          </span>
        </div>
        <div className={styles.inboxMain}>
          <div className={styles.inboxBody}>
            {byline}
            {quote}
            {interim}
          </div>
          {!result && (amount || onNotMe || openButton) && (
            <div className={styles.inboxSide}>
              {amount}
              {onNotMe && (
                <Button data-not-me size="sm" variant="ghost" onClick={onNotMe}>
                  {labels.notMe}
                </Button>
              )}
              {openButton}
            </div>
          )}
        </div>
        {result ?? actionContent}
      </div>
    );
  }

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.root, className),
        "data-variant": variant,
        "data-open": open || undefined,
        "data-dimmed": dimmed || undefined,
        "data-collapsed": collapsed || undefined,
        inert: collapsed || undefined,
        children: isHome ? (
          <div className={styles.fold}>{content}</div>
        ) : (
          content
        ),
      },
      props,
    ),
    render,
  );
}
