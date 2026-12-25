import { hasUnspacedScript } from "../../format/search-text";
import { BookOpen, FileText, ListChecks, Target } from "lucide-react";
import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { Card } from "../card";
import { Link } from "../link";
import { Tabs, TabsList, TabsPanel, TabsTab } from "../tabs";
import { Tray, TrayHeader } from "../tray";
import { SearchField } from "./search-field";
import styles from "./search-field.stories.module.css";
import {
  foldSearchText,
  matchesSearchWords,
  searchWords,
} from "./search-words";

export const longSpace = "Partner Operations and Vendor Compliance (EMEA)";
export const longGoal =
  "Crew launch and contract renewals for every EMEA reseller, phase 2";
export const internationalGoal = "採用パイプライン 2026";

function Highlight({
  text,
  query,
}: {
  text: string;
  query: readonly string[];
}) {
  let offset = 0;
  return text.split(/([^\p{L}\p{N}\p{M}]+)/u).map((part) => {
    const key = offset;
    offset += part.length;
    if (!part) return part;
    const folded = foldSearchText(part);
    const prefixMatch = query.find((term) => folded.startsWith(term));
    const characters = Array.from(part.matchAll(/[^\p{M}]\p{M}*/gu));
    if (prefixMatch) {
      const end =
        characters[Array.from(prefixMatch).length]?.index ?? part.length;
      return (
        <Fragment key={key}>
          <mark>{part.slice(0, end)}</mark>
          {part.slice(end)}
        </Fragment>
      );
    }
    const innerMatch = query.find(
      (term) => hasUnspacedScript(term) && folded.includes(term),
    );
    if (!innerMatch) return part;
    const clusters = /[^\p{M}]\p{M}*/gu;
    const startIndex = Array.from(
      folded.slice(0, folded.indexOf(innerMatch)).matchAll(clusters),
    ).length;
    const endIndex =
      startIndex + Array.from(innerMatch.matchAll(clusters)).length;
    const start = characters[startIndex]?.index ?? 0;
    const end = characters[endIndex]?.index ?? part.length;
    return (
      <Fragment key={key}>
        {part.slice(0, start)}
        <mark>{part.slice(start, end)}</mark>
        {part.slice(end)}
      </Fragment>
    );
  });
}

export type SearchGoal = {
  id: string;
  title: string;
  space: string;
  inOps: boolean;
  due: string;
  state: "on" | "off" | "risk";
  passed: number;
  says: number;
  failed: number;
  total: number;
};

interface GoalSearchProps {
  goals: readonly SearchGoal[];
  renderGoal: (goal: SearchGoal) => ReactNode;
  initialQuery?: string;
  phone?: boolean;
  worst?: boolean;
  disabled?: boolean;
  org?: string;
  ops?: string;
}

export function GoalSearch({
  goals,
  renderGoal,
  initialQuery = "",
  phone = false,
  worst = false,
  disabled = false,
  org = "Rowanfield",
  ops = "Customer research",
}: GoalSearchProps) {
  const [value, setValue] = useState(initialQuery);
  const [scoped, setScoped] = useState(true);
  const region = useRef<HTMLElement>(null);
  const input = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    region.current = document.body;
  }, []);
  const terms = searchWords(value);
  const inScope = goals.filter((goal) => !(scoped || phone) || goal.inOps);
  const shown =
    value.trim() && !terms.length
      ? []
      : inScope.filter((goal) => matchesSearchWords(goal.title, terms));
  const scopeName = scoped ? (worst ? longSpace : ops) : org;
  const count = phone
    ? terms.length && shown.length
      ? `${String(shown.length)} of ${String(inScope.length)}`
      : ""
    : shown.length === goals.length
      ? `${String(goals.length)} goals`
      : shown.length
        ? `${String(shown.length)} of ${String(goals.length)}`
        : "";

  return (
    <Tray aria-label="Goals" className={styles.tray}>
      <TrayHeader icon={Target} heading={<h2>Goals</h2>} />
      <Card
        size="tight"
        className={styles.goalSheet}
        data-phone={phone || undefined}
      >
        <SearchField
          label={`Search goals in ${scopeName}`}
          placeholder="Search goals"
          value={value}
          onValueChange={setValue}
          inputRef={input}
          disabled={disabled}
          variant={phone ? "phone" : "list"}
          shortcutScope={phone ? undefined : region}
          scope={
            phone
              ? undefined
              : {
                  label: `in ${scopeName}`,
                  removeLabel: `Search all of ${org}, not just ${scopeName}`,
                  onRemove: scoped
                    ? () => {
                        setScoped(false);
                      }
                    : undefined,
                }
          }
        />
        <p className={styles.count} aria-live="polite">
          {count}
        </p>
        {shown.length ? (
          <ul className={styles.goals}>
            {shown.map((goal) => (
              <li key={goal.id}>{renderGoal(goal)}</li>
            ))}
          </ul>
        ) : phone ? (
          <p className={styles.noHits}>
            No goals in {scopeName} match '{value.trim()}'
          </p>
        ) : (
          <div className={styles.noGoals}>
            <p>
              No goals in {scopeName} match '{value.trim()}'
            </p>
            <Link
              render={<button type="button" />}
              onClick={() => {
                setValue("");
                input.current?.focus({ preventScroll: true });
              }}
            >
              Clear search
            </Link>
          </div>
        )}
      </Card>
    </Tray>
  );
}

const kindInfo = {
  all: { label: "All", empty: "Nothing in Rowanfield matches" },
  goal: { label: "Goals", icon: Target, empty: "No goals match" },
  task: { label: "Tasks", icon: ListChecks, empty: "No tasks match" },
  knowledge: {
    label: "Knowledge",
    icon: BookOpen,
    empty: "Nothing in Knowledge matches",
  },
  file: { label: "Files", icon: FileText, empty: "No files match" },
} as const;

type Kind = keyof typeof kindInfo;
const kinds: readonly Kind[] = ["all", "goal", "task", "knowledge", "file"];

export type SearchRecord = {
  kind: Exclude<Kind, "all">;
  title: string;
  space: string;
  meta: string;
  key?: string;
  texts?: readonly string[];
};

export function ScopeSearch({
  records,
  initialQuery = "list",
  initialKind = "all",
}: {
  records: readonly SearchRecord[];
  initialQuery?: string;
  initialKind?: Kind;
}) {
  const [value, setValue] = useState(initialQuery);
  const terms = searchWords(value);
  const hits = terms.length
    ? records.flatMap((record) => {
        const titleMatch = matchesSearchWords(record.title, terms);
        const text = titleMatch
          ? undefined
          : record.texts?.find((candidate) =>
              matchesSearchWords(candidate, terms),
            );
        return titleMatch || text ? [{ record, titleMatch, text }] : [];
      })
    : [];
  const scopes = kinds.map((kind) => ({
    kind,
    hits:
      kind === "all" ? hits : hits.filter(({ record }) => record.kind === kind),
  }));

  return (
    <Card className={styles.scopeSheet} size="tight">
      <SearchField
        variant="scoped"
        label="Search Rowanfield"
        placeholder="Search Rowanfield"
        value={value}
        onValueChange={setValue}
      />
      <Tabs
        defaultValue={initialKind}
        activation="automatic"
        loop
        variant="section"
        className={styles.tabs}
      >
        <TabsList aria-label="Show" className={styles.tabList}>
          {scopes.map(({ kind, hits }) => (
            <TabsTab key={kind} value={kind} className={styles.tab}>
              {kindInfo[kind].label}
              {!!terms.length && <span>{hits.length}</span>}
            </TabsTab>
          ))}
        </TabsList>
        {scopes.map(({ kind, hits }) => (
          <TabsPanel key={kind} value={kind}>
            {hits.length ? (
              <ul className={styles.hits}>
                {hits.map(({ record, titleMatch, text }) => (
                  <li
                    className={styles.hit}
                    key={`${record.kind}:${record.space}:${record.key ?? record.title}`}
                  >
                    <span className={styles.hitIcon}>
                      <Icon icon={kindInfo[record.kind].icon} />
                    </span>
                    <span className={styles.hitText}>
                      <b>
                        {record.key && (
                          <span className={styles.hitKey}>{record.key}</span>
                        )}
                        {titleMatch ? (
                          <Highlight text={record.title} query={terms} />
                        ) : (
                          record.title
                        )}
                      </b>
                      <small>
                        {record.space} ·{" "}
                        {text ? (
                          <Highlight text={text} query={terms} />
                        ) : (
                          record.meta
                        )}
                      </small>
                    </span>
                  </li>
                ))}
              </ul>
            ) : (
              <p className={styles.noHits}>
                {terms.length
                  ? `${kindInfo[kind].empty} '${value.trim()}'`
                  : "Type to search Rowanfield."}
              </p>
            )}
          </TabsPanel>
        ))}
      </Tabs>
    </Card>
  );
}
