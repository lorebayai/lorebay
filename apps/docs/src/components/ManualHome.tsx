import { useEffect, useRef, type ReactNode } from "react";
import Link from "@docusaurus/Link";
import Translate, { translate } from "@docusaurus/Translate";
import SearchBar from "@theme/SearchBar";
import { Icon } from "@lorebay/ui/icon";
import { Search } from "lucide-react";
import { HOME_PRIMARY_LINKS, HOME_TOPICS } from "../manual-data";
import styles from "./ManualHome.module.css";

export default function ManualHome(): ReactNode {
  const searchWrapRef = useRef<HTMLDivElement>(null);
  const searchLabel = translate({
    id: "theme.SearchBar.label",
    message: "Search the manual",
  });

  useEffect(() => {
    const input = searchWrapRef.current?.querySelector<HTMLInputElement>(
      "input.navbar__search-input",
    );
    if (input) {
      input.placeholder = searchLabel;
      input.setAttribute("aria-label", searchLabel);
    }
  }, [searchLabel]);

  return (
    <div className={styles.page}>
      <h1 className={styles.title}>
        <Translate id="manual.home.title">What do you want to do?</Translate>
      </h1>

      <div
        ref={searchWrapRef}
        className={styles.searchWrap}
        data-manual-home-search=""
      >
        <Icon icon={Search} size="md" className={styles.searchGlyph} />
        <SearchBar />
      </div>

      <ul className={styles.primaryList}>
        {HOME_PRIMARY_LINKS.map((item) => (
          <li key={item.to} className={styles.primaryItem}>
            <Link to={item.to} className={styles.primaryLink}>
              {translate({ id: item.labelId, message: item.defaultLabel })}
            </Link>
          </li>
        ))}
      </ul>

      <section className={styles.topicsSection} aria-labelledby="home-topics">
        <h2 id="home-topics" className={styles.topicsHeading}>
          <Translate id="manual.home.topicsHeading">I need help with</Translate>
        </h2>
        <ul className={styles.topicsGrid}>
          {HOME_TOPICS.map((topic) => (
            <li
              key={topic.to}
              className={styles.topicItem}
              data-col={topic.column}
            >
              <Link to={topic.to} className={styles.topicLink}>
                {translate({ id: topic.labelId, message: topic.defaultLabel })}
              </Link>
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}
