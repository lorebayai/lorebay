import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import {
  followRouteLink,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import type { OverlayLifecycle } from "../../../shell/overlay-presence";
import { shownTarget, type Request } from "../../spaces/requests/request";
import { InlineDecision } from "../../spaces/requests/waiting-on-you/inline-decision";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { Figure } from "@lorebay/ui/figure";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@lorebay/ui/menu";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { RequestChip } from "@lorebay/ui/request-chip";
import type { Translate } from "@lorebay/ui/messages";
import { Spot } from "@lorebay/ui/spot";
import { Tile } from "@lorebay/ui/tile";
import { Receipt, type DecisionReceipt } from "@lorebay/ui/waiting-card";
import { widgetTint } from "@lorebay/ui/widget-content";
import { ChevronRight, Ellipsis, X } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { catalog, widgetIcons, type WidgetKind } from "./catalog";
import css from "./home-page-view.module.css";
import type { HomeContributor, HomeSpace } from "./model";

import {
  defaultPreferences,
  type Filter,
  type Option,
  type Preferences,
} from "./widget-options";
import { DotValues } from "@lorebay/ui/ltr-value";

export function WidgetOptions({
  title,
  prefs,
  onPrefs,
  orders = [],
  filters = [],
}: {
  title: string;
  prefs: Preferences;
  onPrefs: (prefs: Preferences) => void;
  orders?: readonly Option[];
  filters?: readonly Filter[];
}) {
  const t = useTranslations();
  if (!orders.length && !filters.length) return null;
  return (
    <Menu>
      <MenuTrigger
        render={
          <IconButton
            className={css.touchIcon}
            label={t("web.home.widgets.optionsLabel", { title })}
            icon={Ellipsis}
          />
        }
      />
      <MenuContent>
        {orders.length > 0 && (
          <MenuGroup>
            <MenuGroupLabel>{t("web.home.widgets.order")}</MenuGroupLabel>
            <MenuRadioGroup
              value={prefs.order}
              onValueChange={(order) => {
                onPrefs({ ...prefs, order });
              }}
            >
              {orders.map(({ value, label }) => (
                <MenuRadioItem key={value} value={value}>
                  {label}
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuGroup>
        )}
        {filters.map(({ key, label, options }) => (
          <MenuGroup key={key}>
            <MenuSeparator />
            <MenuGroupLabel>{label}</MenuGroupLabel>
            <MenuRadioGroup
              value={prefs.filters[key] ?? ""}
              onValueChange={(filter) => {
                onPrefs({
                  ...prefs,
                  filters: { ...prefs.filters, [key]: filter },
                });
              }}
            >
              <MenuRadioItem value="">
                {t("web.home.widgets.all")}
              </MenuRadioItem>
              {options.map(({ value, label }) => (
                <MenuRadioItem key={value} value={value}>
                  {label}
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuGroup>
        ))}
      </MenuContent>
    </Menu>
  );
}

export function WidgetCard({
  kind,
  spaces,
  title: suppliedTitle,
  children,
  onOpen,
  href,
  onNavigate,
  prefs = defaultPreferences,
  onPrefs,
  orders,
  filters,
  scopes,
  onClear,
  onRetry,
  loading = false,
  preview = false,
  waiting = false,
}: {
  kind: WidgetKind;
  spaces: readonly HomeSpace[];
  title?: string;
  children: ReactNode;
  onOpen?: () => void;
  href?: string;
  onNavigate?: (href: string) => void;
  prefs?: Preferences;
  orders?: readonly Option[];
  filters?: readonly Filter[];
  onPrefs?: (prefs: Preferences) => void;
  scopes?: readonly string[];
  onClear?: (scope: string) => void;
  /** The widget couldn't load; this replaces its children with the failure. */
  onRetry?: () => void;
  loading?: boolean;
  waiting?: boolean;
  preview?: boolean;
}) {
  const t = useTranslations();
  const title = suppliedTitle ?? catalog(t)[kind].title;
  const IconType = widgetIcons[kind];
  const titled = useRef<HTMLHeadingElement>(null);
  const [failure, setFailure] = useState<"none" | "current" | "recovered">(
    "none",
  );
  if (onRetry && failure !== "current") setFailure("current");
  if (!onRetry && !loading && failure === "current") setFailure("recovered");
  const showFailure = Boolean(onRetry) || (loading && failure === "current");
  const heading = (
    <h2
      ref={titled}
      tabIndex={-1}
      className={css.widgetTitle}
      aria-label={kind === "pinned" && onOpen && !preview ? title : undefined}
    >
      {href && !preview ? (
        <a
          className={css.widgetTitleAction}
          href={href}
          onClick={(event) => {
            followRouteLink(event, href, onNavigate);
          }}
        >
          {title} <Icon icon={ChevronRight} className={css.headArrow} />
        </a>
      ) : onOpen && !preview ? (
        <button
          className={css.widgetTitleAction}
          type="button"
          aria-label={
            kind === "pinned"
              ? t("web.home.widgets.seeAllPins", { title })
              : undefined
          }
          onClick={onOpen}
        >
          {title} <Icon icon={ChevronRight} className={css.headArrow} />
        </button>
      ) : (
        <span>{title}</span>
      )}
    </h2>
  );
  // A space the reader left has no name here, so it gets no chip.
  const knownScopes =
    scopes?.filter((scope) => spaces.some(({ id }) => id === scope)) ?? [];
  const menu = onPrefs && !preview && (
    <WidgetOptions
      title={title}
      prefs={prefs}
      onPrefs={onPrefs}
      orders={orders}
      filters={filters}
    />
  );
  const content = (
    <>
      {knownScopes.length > 0 && (
        <div className={css.scopes}>
          {knownScopes.map((scope) => (
            <Button
              type="button"
              size="sm"
              variant="secondary"
              key={scope}
              trailingIcon={X}
              disabled={!onClear}
              aria-label={t("web.home.widgets.clearFilter", {
                space: `\u2068${spaces.find(({ id }) => id === scope)?.name ?? scope}\u2069`,
              })}
              onClick={({ currentTarget: chip }) => {
                const next =
                  chip.nextElementSibling ?? chip.previousElementSibling;
                (next instanceof HTMLElement ? next : titled.current)?.focus();
                onClear?.(scope);
              }}
            >
              {spaces.find(({ id }) => id === scope)?.name ?? scope}
            </Button>
          ))}
        </div>
      )}
      <div className={css.widgetBody}>
        {failure !== "none" ? (
          // Figure needs the same mount to restore focus and announce retry success.
          <Figure
            render={<div />}
            role="group"
            name={title}
            title={title}
            state={
              showFailure
                ? {
                    kind: "failed",
                    retrying: loading,
                    onRetry: () => onRetry?.(),
                  }
                : { kind: "ready" }
            }
          >
            {showFailure ? undefined : children}
          </Figure>
        ) : (
          children
        )}
      </div>
    </>
  );
  return (
    <section
      className={css.homeCard}
      data-kind={kind}
      data-waiting={waiting || undefined}
    >
      <Card className={waiting ? css.raisedWidget : css.traySheet}>
        <header className={css.raisedHead}>
          <Icon icon={IconType} />
          {heading}
          {menu}
        </header>
        {content}
      </Card>
    </section>
  );
}

function AgentFace({
  request,
  actor,
  compact,
  asks,
}: {
  request: Request;
  actor?: HomeContributor;
  compact?: boolean;
  asks?: boolean;
}) {
  const t = useTranslations();
  const bareName = request.who ?? request.asker;
  const name = request.who ?? request.askerLabel ?? request.asker;
  const harness = request.who ? undefined : request.askerHarness;
  const speaker = (
    <>
      <bdi>{name}</bdi>
      {harness && (
        <>
          {" "}
          <HarnessLogo
            harness={harness}
            namedBy={bareName}
            presentation="nested"
          />
        </>
      )}
    </>
  );
  return (
    <span className={css.agent} data-compact={compact || undefined}>
      <Tile
        size={compact ? "xs" : "sm"}
        tone={widgetTint[actor?.tint ?? 1]}
        letter={Array.from(bareName)[0] ?? ""}
      />
      <span>
        {asks
          ? t.rich("web.home.widgets.asks", { actor: () => speaker })
          : speaker}
      </span>
    </span>
  );
}

export function requestKindText(t: Translate, kind: Request["kind"]): string {
  switch (kind) {
    case "Question":
      return t("web.home.widgets.kindQuestion");
    case "Approval":
      return t("web.home.widgets.kindApproval");
    case "Review":
      return t("web.home.widgets.kindReview");
    case "Goal decision":
      return t("web.home.widgets.kindGoalDecision");
  }
}

export function RequestLine({
  request,
  actor,
  onOpen,
  lead = false,
  receipt,
}: {
  request: Request;
  actor?: HomeContributor;
  onOpen?: () => void;
  lead?: boolean;
  receipt?: DecisionReceipt;
}) {
  const t = useTranslations();
  const words = (
    <>
      <span className={css.requestWords}>
        <span className={css.requestByline}>
          {lead ? (
            <AgentFace
              request={request}
              actor={actor}
              compact
              asks={request.kind === "Question"}
            />
          ) : null}
          {!lead && <span>{requestKindText(t, request.kind)}</span>}
        </span>
        <strong>{request.question}</strong>
        {request.amount && (
          <span className={css.requestByline}>{request.amount}</span>
        )}
      </span>
      <time className={css.age}>{request.age}</time>
    </>
  );
  if (receipt)
    return (
      <div className={css.requestLine} data-request-row={request.id}>
        {words}
        <DecisionReceiptView receipt={receipt} />
      </div>
    );
  return onOpen ? (
    <button
      className={css.requestLine}
      data-request-row={request.id}
      onClick={onOpen}
    >
      {words}
    </button>
  ) : (
    <div className={css.requestLine} data-request-row={request.id}>
      {words}
    </div>
  );
}

export function HomeAnswer({
  request,
  phone = false,
  phoneSummary = false,
  actor,
  shortcuts,
  navigation,
  draft,
  onDraftChange,
  onAnswer,
}: {
  request: Request;
  phone?: boolean;
  phoneSummary?: boolean;
  actor?: HomeContributor;
  shortcuts: boolean;
  navigation: RouteNavigation;
  draft?: string;
  onDraftChange?: (draft: string) => void;
  onAnswer: (
    request: Request,
    label: string,
    held: boolean,
    optionId?: string,
  ) => unknown;
}) {
  return (
    <div className={css.answers} data-phone={phone || undefined}>
      <InlineDecision
        request={request}
        phone={phone}
        phoneSummary={phoneSummary}
        shortcuts={shortcuts}
        navigation={navigation}
        answerLayout={phone ? "phone" : undefined}
        holdKeyboardPicks
        askerTint={actor?.tint}
        draft={draft}
        onDraftChange={onDraftChange}
        onDecision={(_verb, label, held, details) => {
          const result = onAnswer(
            request,
            label,
            held ?? false,
            details?.pickedOptionId,
          );
          return result !== undefined
            ? Promise.resolve(result).then(() => undefined)
            : undefined;
        }}
      />
    </div>
  );
}

export function DecisionReceiptView({ receipt }: { receipt: DecisionReceipt }) {
  return <Receipt receipt={receipt} />;
}

export function WaitingContents({
  requests,
  actor,
  first,
  receipt,
  receiptError,
  statusReceipt,
  shortcuts,
  onAnswer,
  onOpenRequest,
  inboxHref,
  onNavigate,
  navigation,
  phone,
  hideTotal,
  hideMore,
  total,
  spaceName,
  draft,
  onDraftChange,
  preview,
  readOnly = false,
  quiet = false,
}: {
  requests: readonly Request[];
  actor?: HomeContributor;
  first?: Request;
  receipt?: DecisionReceipt;
  receiptError?: string;
  statusReceipt?: DecisionReceipt;
  shortcuts: boolean;
  onAnswer?: (
    request: Request,
    label: string,
    held: boolean,
    optionId?: string,
  ) => unknown;
  onOpenRequest?: (request: Request) => void;
  inboxHref?: string;
  onNavigate?: (href: string) => void;
  navigation: RouteNavigation;
  phone: boolean;
  hideTotal?: boolean;
  hideMore?: boolean;
  total?: number;
  spaceName?: string;
  draft?: string;
  onDraftChange?: (draft: string) => void;
  preview?: boolean;
  readOnly?: boolean;
  quiet?: boolean;
}) {
  const t = useTranslations();
  const format = useFormats();
  if (!requests.length)
    return (
      <div className={css.asleep}>
        <Spot name="empty" />
        <span>{t("web.home.widgets.nothingWaiting")}</span>
        {statusReceipt && (
          <div data-home-status="">
            <Receipt receipt={statusReceipt} />
          </div>
        )}
      </div>
    );
  const shownTotal =
    total !== undefined ? Math.max(total, requests.length) : requests.length;
  const more = shownTotal - 1;
  return (
    <div className={css.waitBody} data-phone={phone || undefined}>
      {!hideTotal && (
        <p
          className={css.waitNumber}
          aria-label={t("web.home.widgets.waitingCountLabel", {
            number: shownTotal,
            count: format.number(shownTotal),
          })}
        >
          <strong>{format.number(shownTotal)}</strong>
          <span>
            {t("web.home.widgets.waitingRequests", { count: shownTotal })}
          </span>
        </p>
      )}
      {first && !preview && (
        <div
          className={css.activeDecision}
          key={first.id}
          data-active-request={first.id}
        >
          <div className={css.decisionQuestion}>
            <div className={css.requestMeta}>
              <AgentFace
                request={first}
                actor={actor}
                asks={first.kind === "Question"}
              />
              {spaceName && <span>{spaceName}</span>}
              {first.blocking && (
                <strong>{t("web.home.widgets.blocking")}</strong>
              )}
              <time>{first.age}</time>
            </div>
            <h3 tabIndex={-1} data-home-question dir="auto">
              {first.question}
            </h3>
          </div>
          {receipt?.onUndo ? (
            <>
              <Receipt receipt={receipt} />
              {receiptError && <p role="alert">{receiptError}</p>}
            </>
          ) : (
            <>
              {!readOnly && (
                <div className={css.decisionAnswers}>
                  {first.options &&
                  first.answerVersion !== undefined &&
                  onAnswer ? (
                    <HomeAnswer
                      request={first}
                      phone={phone}
                      phoneSummary={phone}
                      actor={actor}
                      shortcuts={shortcuts}
                      navigation={navigation}
                      draft={draft}
                      onDraftChange={onDraftChange}
                      onAnswer={onAnswer}
                    />
                  ) : (
                    onOpenRequest && (
                      <Button
                        size={phone ? "touch" : "md"}
                        variant={quiet ? "secondary" : "primary"}
                        onClick={() => {
                          onOpenRequest(first);
                        }}
                      >
                        {first.options
                          ? first.answerVersion !== undefined
                            ? t("web.home.widgets.answer")
                            : t("web.home.widgets.open")
                          : t("web.home.widgets.review")}
                      </Button>
                    )
                  )}
                </div>
              )}
              {receipt && <Receipt receipt={receipt} />}
            </>
          )}
        </div>
      )}
      {statusReceipt && (
        <div data-home-status="">
          <Receipt receipt={statusReceipt} />
        </div>
      )}
      {more > 0 && !hideMore && !preview && inboxHref && (
        <footer className={css.waitFoot}>
          <a
            href={inboxHref}
            onClick={(event) => {
              followRouteLink(event, inboxHref, onNavigate);
            }}
            aria-label={t("web.home.widgets.moreInInboxLabel", {
              number: more,
              count: format.number(more),
            })}
          >
            <span dir="auto">
              {t("web.home.widgets.more", {
                number: more,
                count: format.number(more),
              })}
            </span>
            <Icon icon={ChevronRight} />
          </a>
        </footer>
      )}
    </div>
  );
}

export function QuestionContext({
  request,
  actor,
  space,
  href,
  onNavigate,
}: {
  request: Request;
  actor?: HomeContributor;
  space?: HomeSpace;
  href?: string;
  onNavigate?: (href: string) => void;
}) {
  const t = useTranslations();
  const target = shownTarget(request.target);
  return (
    <div className={css.questionContext}>
      <span className={css.requestMeta}>
        <AgentFace request={request} actor={actor} asks />
        <time>{request.age}</time>
      </span>
      <RequestChip kind={request.kind} blocking={request.blocking} />
      <RequestLink href={href} onNavigate={onNavigate}>
        <DotValues
          values={[
            space?.name ?? request.target.spaceId,
            target?.objectKey,
            target?.title,
          ]}
        />
      </RequestLink>
      {request.meanwhile && (
        <p>
          {t.rich("web.home.widgets.meanwhile", {
            asker: request.askerLabel ?? request.asker,
            text: request.meanwhile,
            askerMark: (chunks) => <bdi>{chunks}</bdi>,
            textMark: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </p>
      )}
    </div>
  );
}

export function QuestionSheet({
  request,
  lifecycle,
  shortcuts,
  actor,
  space,
  onClose,
  onAnswer,
  held,
  receiptError,
  navigation,
  href,
  draft,
  onDraftChange,
  onNavigate,
}: {
  request: Request;
  lifecycle: OverlayLifecycle;
  shortcuts: boolean;
  actor?: HomeContributor;
  space?: HomeSpace;
  held?: DecisionReceipt;
  receiptError?: string;
  navigation: RouteNavigation;
  href?: string;
  draft?: string;
  onDraftChange?: (draft: string) => void;
  onNavigate?: (href: string) => void;
  onClose: () => void;
  onAnswer?: (
    request: Request,
    label: string,
    held: boolean,
    optionId?: string,
  ) => unknown;
}) {
  return (
    <PhoneSheet
      {...lifecycle}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <PhoneSheetContent
        inert={!lifecycle.open}
        variant="question"
        initialFocus="[data-home-question]"
        title={
          <span
            className={css.sheetQuestion}
            tabIndex={-1}
            data-home-question=""
          >
            {request.question}
          </span>
        }
        detail={
          <QuestionContext
            request={request}
            actor={actor}
            space={space}
            href={href}
            onNavigate={onNavigate}
          />
        }
      >
        {held ? (
          <>
            <Receipt receipt={held} />
            {receiptError && <p role="alert">{receiptError}</p>}
          </>
        ) : request.answerVersion === undefined && request.heldSpaceDetail ? (
          <>
            <p>{request.heldSpaceDetail}</p>
            {draft && <textarea readOnly value={draft} />}
          </>
        ) : (
          onAnswer &&
          request.answerVersion !== undefined && (
            <HomeAnswer
              request={request}
              actor={actor}
              shortcuts={shortcuts}
              navigation={navigation}
              draft={draft}
              onDraftChange={onDraftChange}
              phone
              onAnswer={onAnswer}
            />
          )
        )}
      </PhoneSheetContent>
    </PhoneSheet>
  );
}

function RequestLink({
  href,
  onNavigate,
  children,
}: {
  href?: string;
  onNavigate?: (href: string) => void;
  children: ReactNode;
}) {
  if (!href) return <span>{children}</span>;
  return (
    <a
      href={href}
      className={css.recordLink}
      onClick={(event) => {
        followRouteLink(event, href, onNavigate);
      }}
    >
      {children}
      <Icon icon={ChevronRight} />
    </a>
  );
}
