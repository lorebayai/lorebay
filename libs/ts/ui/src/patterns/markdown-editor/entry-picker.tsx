import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
  ComboboxTrigger,
} from "@ui-sdk/react/combobox";
import { useState, type ReactElement } from "react";
import { useTranslations } from "#translator";
import { matchesFoldedText } from "../../format/search-text";
import styles from "./markdown-editor.module.css";

export interface MarkdownEditorEntry {
  /** Unique Knowledge slug used in the Markdown destination. */
  slug: string;
  name: string;
  path: string;
  /** Site-relative path resolved by MarkdownView. */
  href: string;
}

export function EntryPicker({
  entries,
  disabled,
  trigger,
  onOpen,
  onChoose,
}: {
  entries: readonly MarkdownEditorEntry[];
  disabled: boolean;
  trigger: ReactElement<Record<string, unknown>>;
  onOpen: () => void;
  onChoose: (entry: MarkdownEditorEntry) => void;
}) {
  const t = useTranslations();
  const findEntryLabel = t("ui.markdownEditor.markdownEditor.findEntry");
  const [button, setButton] = useState<HTMLButtonElement | null>(null);
  const [query, setQuery] = useState("");
  const results = entries
    .filter(
      ({ name, path }) =>
        matchesFoldedText(name, query) || matchesFoldedText(path, query),
    )
    .slice(0, 6);

  return (
    <Combobox
      autoHighlight="always"
      presentation="popover"
      disabled={disabled}
      filter={false}
      value={null}
      query={query}
      onQueryChange={setQuery}
      onOpenChange={(open, { reason }) => {
        if (open) {
          setQuery("");
          onOpen();
        } else if (reason === "escape-key") {
          button?.focus();
        }
      }}
      onValueChange={(slug: string | null) => {
        const entry = results.find((result) => result.slug === slug);
        if (entry) onChoose(entry);
      }}
    >
      <ComboboxTrigger ref={setButton} render={trigger} />
      <ComboboxContent
        anchor={button}
        align="end"
        sideOffset={6}
        className={styles.picker}
      >
        <ComboboxInput
          autoFocus
          aria-label={findEntryLabel}
          placeholder={findEntryLabel}
          className={styles.query}
        />
        <ComboboxEmpty className={styles.noResults}>
          {query.trim()
            ? t.rich("ui.markdownEditor.markdownEditor.noEntryNamed", {
                query: query.trim(),
                v: (chunks) => <bdi>{chunks}</bdi>,
              })
            : t("ui.markdownEditor.markdownEditor.noEntries")}
        </ComboboxEmpty>
        <ComboboxList
          aria-label={t("ui.markdownEditor.markdownEditor.entries")}
          className={styles.results}
        >
          {results.map(({ slug, name, path }) => (
            <ComboboxItem
              key={slug}
              value={slug}
              label={name}
              className={styles.result}
            >
              <strong>{name}</strong>
              <span>{path}</span>
            </ComboboxItem>
          ))}
        </ComboboxList>
      </ComboboxContent>
    </Combobox>
  );
}
