import { Button } from "@lorebay/ui/button";
import {
  ChapterSpine,
  type ChapterSpineChapter,
} from "@lorebay/ui/chapter-spine";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { FileTile } from "@lorebay/ui/file-tile";
import { Icon } from "@lorebay/ui/icon";
import { TaskLink as Link } from "./frame";
import {
  Tabs,
  TabsIndicator,
  TabsList,
  TabsPanel,
  TabsTab,
} from "@lorebay/ui/tabs";
import { Textarea } from "@lorebay/ui/textarea";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  ArrowRight,
  BookOpen,
  Check,
  ChevronRight,
  FileText,
  FileX,
  Mail,
  RotateCcw,
  Waypoints,
  type LucideIcon,
} from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import { Paper, type Doc } from "@lorebay/ui/result-reader";
import { forWhom, Mark, Name, Named, Who } from "./frame";
import { TaskRecordFacts } from "./task-record";
import { followRouteLink } from "../../../../shell/route-navigation";
import { AskSponsor } from "./task-waiting";
import { QuestionDetails } from "./request-details";
import type { TaskView } from "./use-task";
import css from "./views.module.css";

type Reference = {
  label: string;
  href: string;
};

type TaskReference = Reference & { agent: string; state: string };

export type Suggestion = {
  id: string;
  words: string;
  sent: string;
  pickedUp?: string;
  addressed?: Reference & { when: string; chapter?: number };
  declined?: { words: string; when: string };
  wait?: string;
  withdrawn?: boolean;
};

export type NowContent = {
  headline: string;
  brief: string;
  elapsed?: string;
  waitingFor?: string;
  looking?: readonly string[];
  emails?: { sent: number; total: number };
  steps?: { current: number; total: number };
  chapters?: readonly ChapterSpineChapter[];
  drafts?: readonly Reference[];
  quietPrompt?: string;
  suggestions?: readonly Suggestion[];
};

export type FailedContent = {
  brief: string;
  failure: string;
  expired?: boolean;
  tried: string;
  needs: string;
  next: string;
  retrySummary?: string;
};

export type PlannedContent = {
  brief: string;
  status: string;
  blockedBy?: TaskReference;
  blocks?: TaskReference;
  knowledge?: Reference;
};

export type DeliveredContent = {
  brief: string;
  document: Doc;
};

export type CanceledContent = {
  actor: string;
  why: string;
  at?: number;
  replacement?: TaskReference;
  partial?: string;
  sideEffect?: string;
  followUpPrompt?: string;
};

function TwoTabs({
  view,
  first,
  children,
  details,
}: {
  view: TaskView;
  first: string;
  children: ReactNode;
  details: ReactNode;
}) {
  return (
    <Tabs
      value={view.tab === "details" ? "details" : "result"}
      onValueChange={(tab) => {
        view.setTab(tab === "details" ? "details" : "result");
      }}
    >
      <TabsList className={css.tabs} aria-label="Task views">
        <TabsTab
          className={view.phone ? css.phoneTab : undefined}
          value="result"
        >
          {first}
        </TabsTab>
        <TabsTab
          className={view.phone ? css.phoneTab : undefined}
          value="details"
        >
          Details
        </TabsTab>
        <TabsIndicator />
      </TabsList>
      <TabsPanel value="result" className={css.panel}>
        {children}
      </TabsPanel>
      <TabsPanel value="details" className={css.panel}>
        <dl className={css.details}>{details}</dl>
      </TabsPanel>
    </Tabs>
  );
}

function Detail({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

function Agent({ view }: { view: TaskView }) {
  const { scene } = view;
  const sponsor = forWhom(scene);
  return (
    <>
      <TaskRecordFacts view={view} />
      <Detail label="Works for">
        <Who name={scene.sponsor} words={sponsor === "you" ? "You" : sponsor} />
      </Detail>
    </>
  );
}

function SponsorQuestions({ view }: { view: TaskView }) {
  if (!view.sponsorQuestions.length) return null;
  return (
    <Detail label="Questions you sent">
      <ul className={css.sponsorQuestions}>
        {view.sponsorQuestions.map(({ words, status }, index) => (
          <li key={index}>
            <q>{words}</q>
            <small>{status ?? `Waiting on ${view.scene.sponsor}`}</small>
          </li>
        ))}
      </ul>
    </Detail>
  );
}

function Suggest({
  view,
  suggestions,
}: {
  view: TaskView;
  suggestions?: readonly Suggestion[];
}) {
  const [text, setText] = useState("");
  const sent = suggestions ?? [];
  const [announcement, setAnnouncement] = useState("");
  const { agent } = view.scene;
  const hintId = useId();
  const label = `Suggest something to ${agent}`;

  return (
    <section className={css.suggest} aria-label={`Suggest to ${agent}`}>
      {view.onSuggest && (
        <form
          className={css.field}
          onSubmit={(event) => {
            event.preventDefault();
            const words = text.trim();
            if (!words || !view.onSuggest) return;
            view.onSuggest(words);
            setText("");
            setAnnouncement(`Suggestion sent to ${agent}`);
          }}
        >
          <div className={css.fieldRow}>
            <Textarea
              className={css.fieldInput}
              data-phone={view.phone || undefined}
              aria-label={label}
              aria-describedby={hintId}
              placeholder={label}
              rows={1}
              maxRows={4}
              maxLength={2000}
              value={text}
              onChange={(event) => {
                setText(event.target.value);
              }}
            />
            <Button
              type="submit"
              size={view.buttonSize}
              disabled={!text.trim() || !view.onSuggest}
            >
              Send
            </Button>
          </div>
          <p id={hintId} className={css.hint}>
            <Name name={agent} /> gets it at its next call.
          </p>
        </form>
      )}
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      {sent.length > 0 && (
        <ul className={css.sent}>
          {sent.map(
            ({
              id,
              words,
              sent: when,
              pickedUp,
              addressed,
              declined,
              wait,
              withdrawn,
            }) => (
              <li key={id}>
                <Mark name={view.scene.viewer} />
                <span>
                  <q>{words}</q>
                  <small>
                    {withdrawn ? "Withdrawn just now" : `Sent ${when}`}
                  </small>
                  {pickedUp && <small>Picked up · {pickedUp}</small>}
                  {addressed && (
                    <small>
                      Addressed · {addressed.when} ·{" "}
                      <Link
                        href={addressed.href}
                        onClick={(event) => {
                          if (addressed.chapter) {
                            event.preventDefault();
                            view.openHistory(addressed.chapter);
                          }
                        }}
                      >
                        {addressed.label}
                      </Link>
                    </small>
                  )}
                  {declined && (
                    <small>
                      Not taken up · {declined.when} · <q>{declined.words}</q>
                    </small>
                  )}
                  {wait && !withdrawn && <small>{wait}</small>}
                  {wait && !withdrawn && !view.isSponsor && (
                    <AskSponsor
                      view={view}
                      topic="suggestion"
                      label={`Ask ${view.scene.sponsor.split(" ")[0] ?? view.scene.sponsor} about ${agent}`}
                    />
                  )}
                </span>
                {!withdrawn && !pickedUp && view.onWithdrawSuggestion && (
                  <Button
                    size={view.buttonSize}
                    variant="ghost"
                    onClick={() => {
                      view.onWithdrawSuggestion?.(id);
                      setAnnouncement("Suggestion withdrawn");
                    }}
                  >
                    Withdraw
                  </Button>
                )}
              </li>
            ),
          )}
        </ul>
      )}
    </section>
  );
}

function Letters({ sent, total }: NonNullable<NowContent["emails"]>) {
  return (
    <ol className={css.letters} aria-hidden="true">
      {Array.from({ length: total }, (_, index) => (
        <li key={index} data-sent={index < sent || undefined}>
          <Icon icon={Mail} />
        </li>
      ))}
    </ol>
  );
}

function Steps({
  current,
  total,
  agent,
}: NonNullable<NowContent["steps"]> & { agent: string }) {
  return (
    <div className={css.steps}>
      <p>
        <Name name={agent} />
        ’s steps · {current} of {total}
      </p>
      <div className={css.stepMarks} aria-hidden="true">
        {Array.from({ length: total }, (_, index) => (
          <span
            key={index}
            data-step={
              index + 1 === current
                ? "current"
                : index + 1 < current
                  ? "complete"
                  : "later"
            }
          />
        ))}
      </div>
    </div>
  );
}

function Drafts({
  items,
  navigate,
}: {
  items: readonly Reference[];
  navigate: (href: string) => void;
}) {
  const headingId = useId();
  return (
    <section className={css.drafts} aria-labelledby={headingId}>
      <h2 id={headingId}>Result so far</h2>
      <ul>
        {items.map(({ label, href }) => (
          <li key={href}>
            <FileTile
              draft
              variant="row"
              name={label}
              href={href}
              onClick={(event) => {
                followRouteLink(event, href, navigate);
              }}
              preview={{ kind: "pdf", draw: "doc", title: "", sub: "" }}
            />
          </li>
        ))}
      </ul>
    </section>
  );
}

export function NowView({
  view,
  content,
  compact = false,
}: {
  view: TaskView;
  content?: NowContent;
  compact?: boolean;
}) {
  const [live, setLive] = useState(compact);
  const [manualQuiet, setManualQuiet] = useState<string>();
  const [manualQuietAttempt, setManualQuietAttempt] = useState(0);
  const outlineId = useId();
  if (!content) return null;
  const { scene } = view;
  const canCopy = Boolean(view.quietPrompt) && !view.phone;
  const askQuiet =
    Boolean(content.quietPrompt) && view.canAct && !view.isSponsor;
  const hasOutline = !!content.chapters?.length;
  const displayOutline = view.phone || compact;
  return (
    <TwoTabs
      view={view}
      first="Now"
      details={
        <>
          <Detail label="Asked for">{content.brief}</Detail>
          <Agent view={view} />
          {scene.claimLapsed && <Detail label="Claim">claim lapsed</Detail>}
          <RelatedTask view={view} />
          <SponsorQuestions view={view} />
        </>
      }
    >
      <div
        className={css.now}
        data-working=""
        data-phone={view.phone || undefined}
      >
        <div className={css.sentence}>
          <span className={css.pair} aria-hidden="true">
            <Mark name={scene.agent} size="lg" />
            {content.waitingFor && !view.phone && (
              <>
                <Icon icon={ArrowRight} />
                <Mark name={content.waitingFor} size="lg" />
              </>
            )}
          </span>
          <p>
            <small>
              <Name name={scene.agent} />
              {content.waitingFor ? (
                <>
                  {" "}
                  asked <Who name={content.waitingFor} size="xs" />
                </>
              ) : (
                " says"
              )}
            </small>
            <strong>
              {content.waitingFor && scene.ask ? (
                <QuestionDetails ask={scene.ask}>
                  <q>{scene.ask.title}</q>
                </QuestionDetails>
              ) : (
                content.headline
              )}
            </strong>
          </p>
        </div>
        {(content.emails || content.steps || !!content.looking?.length) && (
          <div className={css.workingFigure}>
            {content.emails && <Letters {...content.emails} />}
            {content.steps && (
              <Steps {...content.steps} agent={view.scene.agent} />
            )}
            {!!content.looking?.length && (
              <div className={css.presence}>
                {content.looking.map((name) => (
                  <span key={name}>
                    <Who name={name} size="xs" /> is looking
                  </span>
                ))}
              </div>
            )}
          </div>
        )}
        <div className={css.workControls}>
          {(hasOutline || canCopy || askQuiet) && (
            <div className={css.way}>
              {hasOutline &&
                (view.phone ? (
                  <button
                    type="button"
                    className={css.outlineRow}
                    aria-expanded={live}
                    aria-controls={live ? outlineId : undefined}
                    onClick={() => {
                      setLive(!live);
                    }}
                  >
                    <span>{live ? "Hide outline" : "Open outline"}</span>
                    <Icon icon={ChevronRight} />
                  </button>
                ) : (
                  <Button
                    size={view.buttonSize}
                    leadingIcon={Waypoints}
                    aria-expanded={live}
                    aria-controls={live ? outlineId : undefined}
                    onClick={() => {
                      setLive(!live);
                    }}
                  >
                    {live
                      ? displayOutline
                        ? "Hide outline"
                        : "Close live view"
                      : displayOutline
                        ? "Open outline"
                        : "Open live view"}
                  </Button>
                ))}
              {askQuiet && (
                <AskSponsor
                  view={view}
                  topic="quiet"
                  label={`Ask ${scene.sponsor.split(" ")[0] ?? scene.sponsor} about ${scene.agent}`}
                />
              )}
              {canCopy && view.quietPrompt && (
                <>
                  <CopyButton
                    size={view.buttonSize}
                    text={view.quietPrompt}
                    label={`Copy a prompt for ${scene.agent}`}
                    copiedLabel="Copied"
                    failureAnnouncement=""
                    onResult={(result) => {
                      if (result === "failed")
                        setManualQuietAttempt((attempt) => attempt + 1);
                      setManualQuiet(
                        result === "failed" ? view.quietPrompt : undefined,
                      );
                    }}
                  />
                  {manualQuiet === view.quietPrompt && (
                    <ManualCopy
                      key={manualQuietAttempt}
                      label="Continue prompt to copy by hand"
                      value={manualQuiet}
                    />
                  )}
                </>
              )}
            </div>
          )}
          {live && content.chapters && (
            <section
              id={outlineId}
              className={css.outline}
              aria-label={displayOutline ? "Outline" : "Live view"}
            >
              <ChapterSpine
                chapters={content.chapters}
                variant={displayOutline ? "down" : "across"}
              />
            </section>
          )}
          {view.canAct && (
            <Suggest view={view} suggestions={content.suggestions} />
          )}
          {!!content.drafts?.length && (
            <Drafts items={content.drafts} navigate={view.navigate} />
          )}
        </div>
      </div>
    </TwoTabs>
  );
}

function RelatedTask({ view }: { view: TaskView }) {
  const related = view.scene.relatedTask;
  if (!related) return null;
  return (
    <Detail label={related.relation}>
      <Link
        href={related.href}
        onClick={(event) => {
          if (
            event.button !== 0 ||
            event.ctrlKey ||
            event.metaKey ||
            event.shiftKey ||
            event.altKey
          )
            return;
          event.preventDefault();
          view.navigate(related.href);
        }}
      >
        {related.title}
      </Link>
    </Detail>
  );
}

function ReportedReason({
  actor,
  words,
  failure,
}: {
  actor: string;
  words: string;
  failure?: boolean;
}) {
  return (
    <div className={css.sentence}>
      <Mark name={actor} size="lg" />
      <p>
        <small>
          <Name name={actor} /> {failure ? "reports it failed:" : "says"}
        </small>
        <strong>
          <q>{words}</q>
        </strong>
      </p>
    </div>
  );
}

function ReasonRows({
  rows,
}: {
  rows: readonly { icon: LucideIcon; label: string; detail: ReactNode }[];
}) {
  return (
    <dl className={css.reasons}>
      {rows.map(({ icon, label, detail }) => (
        <div key={label}>
          <dt>
            <Icon icon={icon} /> {label}
          </dt>
          <dd>{detail}</dd>
        </div>
      ))}
    </dl>
  );
}

export function FailedView({
  view,
  content,
}: {
  view: TaskView;
  content?: FailedContent;
}) {
  if (!content) return null;
  const rows = [
    { icon: RotateCcw, label: "Tried", detail: <Named>{content.tried}</Named> },
    { icon: FileX, label: "Needs", detail: <Named>{content.needs}</Named> },
    { icon: ArrowRight, label: "Next", detail: <Named>{content.next}</Named> },
  ];
  return (
    <TwoTabs
      view={view}
      first="What happened"
      details={
        <>
          <Detail label="Asked for">{content.brief}</Detail>
          <Agent view={view} />
          <RelatedTask view={view} />
          <SponsorQuestions view={view} />
        </>
      }
    >
      <div className={css.now} data-phone={view.phone || undefined}>
        {!content.expired && (
          <ReportedReason
            actor={view.scene.agent}
            words={content.failure}
            failure
          />
        )}
        <ReasonRows rows={rows} />
      </div>
    </TwoTabs>
  );
}

export function DeliveredWork({ content }: { content?: DeliveredContent }) {
  if (!content) return null;
  return (
    <div className={css.sheet}>
      <Paper doc={content.document} />
    </div>
  );
}

function TaskReferenceRow({ item }: { item: TaskReference }) {
  return (
    <Link href={item.href} className={css.dependency}>
      <Mark name={item.agent} size="md" />
      <span>
        <strong>{item.label}</strong>
        <small>
          {item.state} · <Name name={item.agent} />
        </small>
      </span>
    </Link>
  );
}

export function PlannedView({
  view,
  content,
}: {
  view: TaskView;
  content?: PlannedContent;
}) {
  if (!content) return null;
  const { scene } = view;
  return (
    <TwoTabs view={view} first="Brief" details={<Agent view={view} />}>
      <div className={css.now} data-phone={view.phone || undefined}>
        <div className={css.sentence}>
          <Mark name={scene.agent} size="lg" />
          <p>
            <small>
              <Name name={scene.agent} /> planned
            </small>
            <strong>
              <q>{content.brief}</q>
            </strong>
          </p>
        </div>
        {content.blockedBy && (
          <ol className={css.path} aria-label="What comes first">
            <li>
              <TaskReferenceRow item={content.blockedBy} />
            </li>
            <li aria-hidden="true">
              <Icon icon={ArrowRight} />
            </li>
            <li data-here="">
              <span className={css.dependency}>
                <Mark name={scene.agent} size="md" />
                <span>
                  <strong>{scene.title}</strong>
                  <small>{content.status}</small>
                </span>
              </span>
            </li>
          </ol>
        )}
        {content.blocks && (
          <section className={css.taskRefs} aria-label="Blocked tasks">
            <p>Blocked by this task</p>
            <TaskReferenceRow item={content.blocks} />
          </section>
        )}
        {content.knowledge && (
          <ul className={css.references}>
            <li>
              <Link href={content.knowledge.href} className={css.reference}>
                <Icon icon={BookOpen} className={css.rowMark} />
                <span>
                  <strong>{content.knowledge.label}</strong>
                  <small>
                    Knowledge <Name name={scene.agent} /> follows
                  </small>
                </span>
              </Link>
            </li>
          </ul>
        )}
      </div>
    </TwoTabs>
  );
}

export function CanceledView({
  view,
  content,
}: {
  view: TaskView;
  content?: CanceledContent;
}) {
  const [manualFollowUp, setManualFollowUp] = useState<string>();
  const [manualFollowUpAttempt, setManualFollowUpAttempt] = useState(0);
  if (!content) return null;
  const why = view.cancelReason || content.why;
  const actor = view.cancelReason ? view.scene.viewer : content.actor;
  const rows = content.partial
    ? [
        {
          icon: FileText,
          label: "Partial result",
          detail: <Named>{content.partial}</Named>,
        },
      ]
    : [];
  if (content.sideEffect) {
    rows.push({
      icon: Check,
      label: "Side effects",
      detail: <Named>{content.sideEffect}</Named>,
    });
  }
  if (content.replacement) {
    const { href, label, agent, state } = content.replacement;
    rows.unshift({
      icon: ArrowRight,
      label: "Superseded by",
      detail: (
        <span className={css.replacement}>
          <Link href={href}>{label}</Link>
          <small>
            <Who name={agent} size="xs" /> · {state}
          </small>
        </span>
      ),
    });
  }
  return (
    <TwoTabs
      view={view}
      first="What happened"
      details={
        <>
          <Agent view={view} />
          <RelatedTask view={view} />
        </>
      }
    >
      <div className={css.now} data-phone={view.phone || undefined}>
        <ReportedReason actor={actor} words={why} />
        {rows.length > 0 && <ReasonRows rows={rows} />}
        {view.availability === "ready" && content.followUpPrompt && (
          <>
            <CopyButton
              size={view.buttonSize}
              className={css.followUp}
              text={content.followUpPrompt}
              label="Copy a prompt to start a follow-up"
              copiedLabel="Copied"
              failureAnnouncement=""
              onResult={(result) => {
                if (result === "failed")
                  setManualFollowUpAttempt((attempt) => attempt + 1);
                setManualFollowUp(
                  result === "failed" ? content.followUpPrompt : undefined,
                );
              }}
            />
            {manualFollowUp === content.followUpPrompt && (
              <ManualCopy
                key={manualFollowUpAttempt}
                label="Follow-up prompt to copy by hand"
                value={manualFollowUp}
              />
            )}
          </>
        )}
      </div>
    </TwoTabs>
  );
}
