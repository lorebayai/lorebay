import { useEffect, useRef, useState, type ReactNode } from "react";
import Translate, { translate } from "@docusaurus/Translate";
import useDocusaurusContext from "@docusaurus/useDocusaurusContext";
import { Button } from "@lorebay/ui/button";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import Marked, { breakable } from "./Marked";
import {
  plainMeaning,
  readableCell,
  readableValue,
  type Setting,
} from "./settings-search";
import styles from "./SettingDetails.module.css";

const COPIED_MS = 2000;

function CopyLine({ text }: { text: string }): ReactNode {
  const [outcome, setOutcome] = useState<"copied" | "failed">();
  const line = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!outcome) return;
    const timer = setTimeout(() => {
      setOutcome(undefined);
    }, COPIED_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [outcome]);
  const copy = translate({ id: "manual.settings.copy", message: "Copy" });
  const copied = translate({ id: "manual.settings.copied", message: "Copied" });
  const failed = translate({
    id: "manual.settings.copyFailed",
    message: "Could not copy",
  });

  async function write() {
    try {
      await navigator.clipboard.writeText(text);
      setOutcome("copied");
    } catch {
      if (line.current) getSelection()?.selectAllChildren(line.current);
      setOutcome("failed");
    }
  }

  return (
    <div className={styles.box}>
      <code ref={line} className={styles.line} dir="ltr">
        {breakable(text)}
      </code>
      <Button
        className={styles.copy}
        successLabel={copied}
        successful={outcome === "copied"}
        onClick={() => void write()}
      >
        {outcome === "failed" ? failed : copy}
      </Button>
      <VisuallyHidden role="status">
        {outcome === "copied" && copied}
        {outcome === "failed" && failed}
      </VisuallyHidden>
    </div>
  );
}

function ProcessNote({ section }: { section: string }): ReactNode {
  if (section === "web") {
    return (
      <p className={styles.muted}>
        <Translate id="manual.settings.webProcess">
          Set this for the web process.
        </Translate>
      </p>
    );
  }
  if (section === "preview-renderer") {
    return (
      <p className={styles.muted}>
        <Translate id="manual.settings.renderer">
          Set this for the preview renderer.
        </Translate>
      </p>
    );
  }
  return null;
}

function Allowed({ range }: { range: string }): ReactNode {
  const { currentLocale } = useDocusaurusContext().i18n;
  const value = (
    <span className={styles.value}>{readableCell(range, currentLocale)}</span>
  );
  return (
    <p className={styles.muted}>
      {range.startsWith("`") ? (
        <Translate id="manual.settings.canSet" values={{ range: value }}>
          {"You can set {range}"}
        </Translate>
      ) : (
        <Translate id="manual.settings.allowed" values={{ range: value }}>
          {"Allowed: {range}"}
        </Translate>
      )}
    </p>
  );
}

function Example({ setting }: { setting: Setting }): ReactNode {
  const { currentLocale } = useDocusaurusContext().i18n;
  if (!setting.env) {
    return (
      <p className={styles.muted}>
        <Translate id="manual.settings.fileOnly">
          Set this in the JSON config file.
        </Translate>
      </p>
    );
  }
  if (setting.example === undefined) return null;
  const amount = /^\d+(ms|s|m|h|d|[KMG]i?B|B)?$/.test(setting.example);
  return (
    <>
      <p className={styles.muted}>
        {amount
          ? translate(
              { id: "manual.settings.exampleOf", message: "Example, {value}:" },
              { value: readableValue(setting.example, currentLocale) },
            )
          : translate({ id: "manual.settings.example", message: "Example:" })}
      </p>
      <CopyLine text={`${setting.env}=${setting.example}`} />
    </>
  );
}

export default function SettingDetails({
  setting,
  terms,
}: {
  setting: Setting;
  terms: readonly string[];
}): ReactNode {
  const shown = `${setting.label}\n${setting.key}`.toLowerCase();
  const meaning = plainMeaning(setting);
  const foundInMeaning = terms.some(
    (term) => !shown.includes(term) && meaning.toLowerCase().includes(term),
  );
  return (
    <div className={styles.details}>
      {foundInMeaning && (
        <p>
          <Marked text={meaning} terms={terms} />
        </p>
      )}
      <Allowed range={setting.range} />
      <ProcessNote section={setting.section} />
      <Example setting={setting} />
    </div>
  );
}
