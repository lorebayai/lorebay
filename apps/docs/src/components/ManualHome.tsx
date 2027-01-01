import { useEffect, useRef, type ReactNode } from "react";
import Link from "@docusaurus/Link";
import SearchBar from "@theme/SearchBar";
import { Icon } from "@lorebay/ui/icon";
import { Search } from "lucide-react";
import { HOME_PRIMARY_LINKS, HOME_TOPICS } from "../manual-data";
import styles from "./ManualHome.module.css";

export default function ManualHome(): ReactNode {
  const searchWrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const input = searchWrapRef.current?.querySelector<HTMLInputElement>(
      "input.navbar__search-input",
    );
    if (input) {
      input.placeholder = "Search the manual";
      input.setAttribute("aria-label", "Search the manual");
    }
  }, []);

  return (
    <div className={styles.page}>
      <h1 className={styles.title}>What do you want to do?</h1>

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
              {item.label}
            </Link>
          </li>
        ))}
      </ul>

      <section className={styles.topicsSection} aria-labelledby="home-topics">
        <h2 id="home-topics" className={styles.topicsHeading}>
          I need help with
        </h2>
        <ul className={styles.topicsGrid}>
          {HOME_TOPICS.map((topic) => (
            <li key={topic.to} className={styles.topicItem}>
              <Link to={topic.to} className={styles.topicLink}>
                {topic.label}
              </Link>
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}
