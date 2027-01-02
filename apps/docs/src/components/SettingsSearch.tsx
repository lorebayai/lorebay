import { useMemo, useRef, useState, type ReactNode } from "react";
import Link from "@docusaurus/Link";
import Translate, { translate } from "@docusaurus/Translate";
import useDocusaurusContext from "@docusaurus/useDocusaurusContext";
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  AccordionTrigger,
} from "@lorebay/ui/accordion";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Input } from "@lorebay/ui/input";
import { LtrValue } from "@lorebay/ui/ltr-value";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Search, X } from "lucide-react";
import Marked from "./Marked";
import SettingDetails from "./SettingDetails";
import {
  popularSettings,
  readableCell,
  searchSettings,
  settingGroups,
  settingId,
  settings,
  type Setting,
} from "./settings-search";
import styles from "./SettingsSearch.module.css";

const FIRST_RESULTS = 50;

function SettingRows({
  rows,
  terms,
  open,
  onOpenChange,
}: {
  rows: readonly Setting[];
  terms: readonly string[];
  open: string[];
  onOpenChange: (open: string[]) => void;
}): ReactNode {
  const { currentLocale } = useDocusaurusContext().i18n;
  return (
    <Accordion
      className={terms.length ? styles.found : undefined}
      multiple
      value={open}
      onValueChange={(value) => {
        onOpenChange(value);
      }}
    >
      {rows.map((setting) => (
        <AccordionItem key={settingId(setting)} value={settingId(setting)}>
          <AccordionHeader className={styles.rowHeader}>
            <AccordionTrigger className={styles.trigger}>
              <span className={styles.row}>
                <span className={styles.name}>
                  <span className={styles.label}>
                    <Marked text={setting.label} terms={terms} />
                  </span>
                  <LtrValue className={styles.key}>
                    <Marked text={setting.key} terms={terms} wraps />
                  </LtrValue>
                </span>
                <span className={styles.default} dir="auto">
                  {setting.defaultDisplay ??
                    readableCell(setting.default, currentLocale)}
                </span>
              </span>
            </AccordionTrigger>
          </AccordionHeader>
          <AccordionPanel className={styles.panel}>
            <SettingDetails setting={setting} terms={terms} />
          </AccordionPanel>
        </AccordionItem>
      ))}
    </Accordion>
  );
}

function GroupList(): ReactNode {
  const { currentLocale } = useDocusaurusContext().i18n;
  return (
    <ul className={styles.groups}>
      {settingGroups.map((group) => (
        <li key={group.id}>
          <Link
            className={styles.group}
            to={`/reference/server-owners/${group.id}`}
          >
            <span>{group.title}</span>
            <span className={styles.count}>
              {new Intl.NumberFormat(currentLocale).format(group.count)}
            </span>
          </Link>
        </li>
      ))}
    </ul>
  );
}

function Overview(): ReactNode {
  const [open, setOpen] = useState<string[]>([]);
  return (
    <>
      <h2 className={styles.heading}>
        <Translate id="manual.settings.changedMost">Changed most</Translate>
      </h2>
      <SettingRows
        rows={popularSettings}
        terms={[]}
        open={open}
        onOpenChange={setOpen}
      />
      <h2 className={styles.heading}>
        <Translate id="manual.settings.all">All settings</Translate>
      </h2>
      <GroupList />
    </>
  );
}

function SearchBox({
  query,
  onQueryChange,
}: {
  query: string;
  onQueryChange: (query: string) => void;
}): ReactNode {
  const input = useRef<HTMLInputElement>(null);
  const { currentLocale } = useDocusaurusContext().i18n;
  const label = translate(
    { id: "manual.settings.find", message: "Find one of {count} settings" },
    { count: new Intl.NumberFormat(currentLocale).format(settings.length) },
  );
  return (
    <div className={styles.field} role="search">
      <Icon icon={Search} size="md" className={styles.glyph} />
      <Input
        ref={input}
        className={styles.input}
        type="search"
        dir="auto"
        aria-label={label}
        placeholder={label}
        autoComplete="off"
        spellCheck={false}
        enterKeyHint="search"
        value={query}
        onValueChange={onQueryChange}
        onKeyDown={(event) => {
          if (event.key !== "Escape" || event.nativeEvent.isComposing) return;
          event.preventDefault();
          onQueryChange("");
        }}
      />
      {query && (
        <IconButton
          className={styles.clear}
          icon={X}
          label={translate({ id: "manual.settings.clear", message: "Clear" })}
          onClick={() => {
            onQueryChange("");
            input.current?.focus();
          }}
        />
      )}
    </div>
  );
}

function Results({
  summary,
  results,
  terms,
  open,
  onOpenChange,
  showAll,
  onShowAll,
}: {
  summary: string;
  results: readonly Setting[];
  terms: readonly string[];
  open: string[];
  onOpenChange: (open: string[]) => void;
  showAll: boolean;
  onShowAll: () => void;
}): ReactNode {
  const { currentLocale } = useDocusaurusContext().i18n;
  const count = new Intl.NumberFormat(currentLocale).format(results.length);
  if (!results.length) {
    return (
      <>
        <p className={styles.nothing}>{summary}</p>
        <GroupList />
      </>
    );
  }
  return (
    <>
      <h2 className={styles.heading}>{summary}</h2>
      <SettingRows
        rows={showAll ? results : results.slice(0, FIRST_RESULTS)}
        terms={terms}
        open={open}
        onOpenChange={onOpenChange}
      />
      {!showAll && results.length > FIRST_RESULTS && (
        <Button className={styles.showAll} onClick={onShowAll}>
          {translate(
            {
              id: "manual.settings.showAll",
              message: "Show all {count} matches",
            },
            { count },
          )}
        </Button>
      )}
    </>
  );
}

export default function SettingsSearch({
  children,
  footer,
}: {
  children: ReactNode;
  footer: ReactNode;
}): ReactNode {
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState<string[]>([]);
  const [showAll, setShowAll] = useState(false);
  const { results, terms } = useMemo(() => searchSettings(query), [query]);
  const { currentLocale } = useDocusaurusContext().i18n;

  function search(next: string) {
    const first = searchSettings(next).results[0];
    setQuery(next);
    setOpen(first ? [settingId(first)] : []);
    setShowAll(false);
  }

  function summary(): string {
    if (!terms.length) return "";
    if (!results.length) {
      return translate(
        {
          id: "manual.settings.nothing",
          message: "No setting matched “{query}”. Try a group:",
        },
        { query: query.trim() },
      );
    }
    return translate(
      { id: "manual.settings.found", message: "{count} found" },
      { count: new Intl.NumberFormat(currentLocale).format(results.length) },
    );
  }

  return (
    <div className={styles.page} data-part-page="">
      <h1 className={styles.title}>
        <Translate id="manual.settings.title">Change settings</Translate>
      </h1>
      <SearchBox query={query} onQueryChange={search} />
      {/* A screen reader announces only a status that was already on the page. */}
      <VisuallyHidden role="status">{summary()}</VisuallyHidden>
      {terms.length ? (
        <Results
          summary={summary()}
          results={results}
          terms={terms}
          open={open}
          onOpenChange={setOpen}
          showAll={showAll}
          onShowAll={() => {
            setShowAll(true);
          }}
        />
      ) : (
        <Overview />
      )}
      <div className={styles.about}>{children}</div>
      {footer}
    </div>
  );
}
