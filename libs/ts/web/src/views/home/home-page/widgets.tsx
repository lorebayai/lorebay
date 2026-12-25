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
import { Spot } from "@lorebay/ui/spot";
import { Tile } from "@lorebay/ui/tile";
import { Tray, TrayHeader } from "@lorebay/ui/tray";
import { Receipt, type DecisionReceipt } from "@lorebay/ui/waiting-card";
import { widgetTint } from "@lorebay/ui/widget-content";
import { ChevronRight, Ellipsis, X } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { catalog, type WidgetKind } from "./catalog";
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
  spaces,
  prefs,
  savedScopes = [],
  onPrefs,
  orders = [],
  filters = [],
}: {
  title: string;
  spaces: readonly HomeSpace[];
  prefs: Preferences;
  savedScopes?: readonly string[];
  onPrefs: (prefs: Preferences) => void;
  orders?: readonly Option[];
  filters?: readonly Filter[];
}) {
  if (!orders.length && !filters.length && !spaces.length) return null;
  const savedChoice = "__saved";
  const selectedSpace =
    prefs.space ??
    (savedScopes.length > 1 ? savedChoice : (savedScopes[0] ?? ""));
  return (
    <Menu>
      <MenuTrigger
        render={
          <IconButton
            className={css.touchIcon}
            label={`${title} options`}
            icon={Ellipsis}
          />
        }
      />
      <MenuContent>
        {orders.length > 0 && (
          <MenuGroup>
            <MenuGroupLabel>Order</MenuGroupLabel>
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
        {spaces.length > 0 && (
          <MenuGroup>
            {orders.length > 0 && <MenuSeparator />}
            <MenuGroupLabel>Space</MenuGroupLabel>
            <MenuRadioGroup
              value={selectedSpace}
              onValueChange={(space) => {
                onPrefs({
                  ...prefs,
                  space: space === savedChoice ? undefined : space,
                });
              }}
            >
              <MenuRadioItem value="">All spaces</MenuRadioItem>
              {savedScopes.length > 1 && (
                <MenuRadioItem value={savedChoice}>
                  Saved spaces · {savedScopes.length}
                </MenuRadioItem>
              )}
              {spaces.map(({ id, name }) => (
                <MenuRadioItem value={id} key={id}>
                  {name}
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
              <MenuRadioItem value="">All</MenuRadioItem>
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
  showSpaceFilter = true,
  title = catalog[kind].title,
  children,
  onOpen,
  href,
  onNavigate,
  prefs = defaultPreferences,
  onPrefs,
  orders,
  filters,
  scopes,
  savedScopes,
  onClear,
  onRetry,
  loading = false,
  preview = false,
  waiting = false,
}: {
  kind: WidgetKind;
  spaces: readonly HomeSpace[];
  showSpaceFilter?: boolean;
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
  savedScopes?: readonly string[];
  onClear?: (scope: string) => void;
  /** The widget couldn't load; this replaces its children with the failure. */
  onRetry?: () => void;
  loading?: boolean;
  waiting?: boolean;
  preview?: boolean;
}) {
  const IconType = catalog[kind].icon;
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
          aria-label={kind === "pinned" ? `${title}, see all pins` : undefined}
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
      spaces={showSpaceFilter ? spaces : []}
      prefs={prefs}
      savedScopes={savedScopes}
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
              aria-label={`Clear ${spaces.find(({ id }) => id === scope)?.name ?? scope} filter`}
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
    <Tray
      className={waiting ? css.flatTray : css.homeTray}
      data-kind={kind}
      data-variant="card"
    >
      {!waiting && (
        <TrayHeader
          icon={IconType}
          heading={heading}
          actions={menu}
          className={css.trayHead}
        />
      )}
      <Card className={waiting ? css.raisedWidget : css.traySheet}>
        {waiting && (
          <header className={css.raisedHead}>
            <Icon icon={IconType} />
            {heading}
            {menu}
          </header>
        )}
        {content}
      </Card>
    </Tray>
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
  const name = request.who ?? request.asker;
  const harness = request.who ? undefined : request.askerHarness;
  return (
    <span className={css.agent} data-compact={compact || undefined}>
      <Tile
        size={compact ? "xs" : "sm"}
        tone={widgetTint[actor?.tint ?? 1]}
        letter={Array.from(name)[0] ?? ""}
      />
      <span>
        <bdi>{name}</bdi>{" "}
        {harness && (
          <HarnessLogo harness={harness} namedBy={name} presentation="nested" />
        )}
        {asks && " asks"}
      </span>
    </span>
  );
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
          {!lead && <span>{request.kind}</span>}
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
  actor,
  shortcuts,
  navigation,
  onAnswer,
}: {
  request: Request;
  phone?: boolean;
  actor?: HomeContributor;
  shortcuts: boolean;
  navigation: RouteNavigation;
  onAnswer: (
    request: Request,
    label: string,
    held: boolean,
    optionId?: string,
  ) => void;
}) {
  return (
    <div className={css.answers} data-phone={phone || undefined}>
      <InlineDecision
        request={request}
        phone={phone}
        shortcuts={shortcuts}
        navigation={navigation}
        answerLayout={phone ? "phone" : undefined}
        holdKeyboardPicks
        askerTint={actor?.tint}
        onDecision={(_verb, label, held, details) => {
          onAnswer(request, label, held ?? false, details?.pickedOptionId);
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
  statusReceipt,
  shortcuts,
  onAnswer,
  onOpenRequest,
  inboxHref,
  onNavigate,
  navigation,
  phone,
  hideTotal,
  preview,
  readOnly = false,
  quiet = false,
}: {
  requests: readonly Request[];
  actor?: HomeContributor;
  first?: Request;
  receipt?: DecisionReceipt;
  statusReceipt?: DecisionReceipt;
  shortcuts: boolean;
  onAnswer?: (
    request: Request,
    label: string,
    held: boolean,
    optionId?: string,
  ) => void;
  onOpenRequest?: (request: Request) => void;
  inboxHref?: string;
  onNavigate?: (href: string) => void;
  navigation: RouteNavigation;
  phone: boolean;
  hideTotal?: boolean;
  preview?: boolean;
  readOnly?: boolean;
  quiet?: boolean;
}) {
  if (!requests.length)
    return (
      <div className={css.asleep}>
        <Spot name="empty" />
        <span>Nothing is waiting on you</span>
        {statusReceipt && (
          <div data-home-status="">
            <Receipt receipt={statusReceipt} />
          </div>
        )}
      </div>
    );
  const more = requests.length - 1;
  return (
    <div className={css.waitBody} data-phone={phone || undefined}>
      {!hideTotal && (
        <p
          className={css.waitNumber}
          aria-label={`${String(requests.length)} waiting on you`}
        >
          <strong>{requests.length}</strong>
          <span>{requests.length === 1 ? "request" : "requests"}</span>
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
              <time>{first.age}</time>
            </div>
            <h3 tabIndex={-1} data-home-question dir="auto">
              {first.question}
            </h3>
          </div>
          {receipt?.onUndo ? (
            <Receipt receipt={receipt} />
          ) : (
            <>
              {!readOnly && (
                <div className={css.decisionAnswers}>
                  {first.options && onAnswer ? (
                    <HomeAnswer
                      request={first}
                      phone={phone}
                      actor={actor}
                      shortcuts={shortcuts}
                      navigation={navigation}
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
                        {first.options ? "Answer" : "Review"}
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
      {more > 0 && !preview && inboxHref && (
        <footer className={css.waitFoot}>
          <a
            href={inboxHref}
            onClick={(event) => {
              followRouteLink(event, inboxHref, onNavigate);
            }}
            aria-label={`${String(more)} more in the Inbox`}
          >
            <span dir="auto">{more} more</span>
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
          Meanwhile, <bdi>{request.asker}</bdi>: <bdi>{request.meanwhile}</bdi>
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
  navigation,
  href,
  onNavigate,
}: {
  request: Request;
  lifecycle: OverlayLifecycle;
  shortcuts: boolean;
  actor?: HomeContributor;
  space?: HomeSpace;
  held?: DecisionReceipt;
  navigation: RouteNavigation;
  href?: string;
  onNavigate?: (href: string) => void;
  onClose: () => void;
  onAnswer?: (
    request: Request,
    label: string,
    held: boolean,
    optionId?: string,
  ) => void;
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
          <Receipt receipt={held} />
        ) : (
          onAnswer && (
            <HomeAnswer
              request={request}
              actor={actor}
              shortcuts={shortcuts}
              navigation={navigation}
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
