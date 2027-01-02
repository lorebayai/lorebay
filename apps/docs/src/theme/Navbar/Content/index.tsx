import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  ErrorCauseBoundary,
  ThemeClassNames,
  useThemeConfig,
} from "@docusaurus/theme-common";
import {
  splitNavbarItems,
  useNavbarMobileSidebar,
} from "@docusaurus/theme-common/internal";
import { useLocation } from "@docusaurus/router";
import useDocusaurusContext from "@docusaurus/useDocusaurusContext";
import { translate } from "@docusaurus/Translate";
import NavbarItem, { type Props as NavbarItemProps } from "@theme/NavbarItem";
import NavbarColorModeToggle from "@theme/Navbar/ColorModeToggle";
import SearchBar from "@theme/SearchBar";
import NavbarMobileSidebarToggle from "@theme/Navbar/MobileSidebar/Toggle";
import NavbarLogo from "@theme/Navbar/Logo";
import { Icon } from "@lorebay/ui/icon";
import { Search, X } from "lucide-react";
import SearchShortcut, {
  OPEN_MOBILE_SEARCH_EVENT,
  triggerManualSearch,
} from "../../../components/SearchShortcut";
import styles from "./styles.module.css";

function useIsHomePath(): boolean {
  const { pathname } = useLocation();
  const {
    siteConfig: { baseUrl },
  } = useDocusaurusContext();
  const normalizedBase = baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`;
  const normalizedPath = pathname.endsWith("/") ? pathname : `${pathname}/`;
  return normalizedPath === normalizedBase;
}

function NavbarItems({
  items,
}: {
  items: ReturnType<typeof useThemeConfig>["navbar"]["items"];
}): ReactNode {
  return (
    <>
      {items.map((item, i) => (
        <ErrorCauseBoundary
          key={i}
          onError={(error) =>
            new Error(
              `A theme navbar item failed to render.\n${JSON.stringify(item, null, 2)}`,
              { cause: error },
            )
          }
        >
          <NavbarItem {...(item as NavbarItemProps)} />
        </ErrorCauseBoundary>
      ))}
    </>
  );
}

export default function NavbarContent(): ReactNode {
  const mobileSidebar = useNavbarMobileSidebar();
  const isHome = useIsHomePath();
  const { pathname } = useLocation();
  const items = useThemeConfig().navbar.items;
  const [leftItems] = splitNavbarItems(items);
  const desktopSearchRef = useRef<HTMLDivElement>(null);
  const mobileSearchRef = useRef<HTMLDivElement>(null);
  const mobileSearchBtnRef = useRef<HTMLButtonElement>(null);
  const [mobileSearchOpen, setMobileSearchOpen] = useState(false);

  const searchLabel = translate({
    id: "theme.SearchBar.label",
    message: "Search the manual",
  });
  const closeSearchLabel = translate({
    id: "manual.search.close",
    message: "Close search",
  });
  const compactPlaceholder = translate({
    id: "manual.search.compactPlaceholder",
    message: "Search",
  });

  const setCompactPlaceholder = useCallback(
    (root: HTMLElement | null) => {
      const input = root?.querySelector<HTMLInputElement>(
        "input.navbar__search-input",
      );
      if (input) {
        input.placeholder = compactPlaceholder;
        input.setAttribute("aria-label", searchLabel);
      }
    },
    [compactPlaceholder, searchLabel],
  );

  useEffect(() => {
    if (!isHome) {
      setCompactPlaceholder(desktopSearchRef.current);
    }
  }, [isHome, pathname, setCompactPlaceholder]);

  useEffect(() => {
    setMobileSearchOpen(false);
  }, [pathname]);

  useEffect(() => {
    if (mobileSidebar.shown) {
      setMobileSearchOpen(false);
    }
  }, [mobileSidebar.shown]);

  useEffect(() => {
    if (!mobileSearchOpen) return;
    setCompactPlaceholder(mobileSearchRef.current);
    const input = mobileSearchRef.current?.querySelector<HTMLInputElement>(
      "input.navbar__search-input",
    );
    input?.focus();

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setMobileSearchOpen(false);
        mobileSearchBtnRef.current?.focus();
      }
    };
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Node)) return;
      if (
        mobileSearchRef.current?.contains(target) ||
        mobileSearchBtnRef.current?.contains(target)
      ) {
        return;
      }
      setMobileSearchOpen(false);
    };
    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("pointerdown", onPointerDown);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("pointerdown", onPointerDown);
    };
  }, [mobileSearchOpen, setCompactPlaceholder]);

  useEffect(() => {
    const onOpenMobileSearch = () => {
      if (isHome) return;
      setMobileSearchOpen(true);
    };
    window.addEventListener(OPEN_MOBILE_SEARCH_EVENT, onOpenMobileSearch);
    return () => {
      window.removeEventListener(OPEN_MOBILE_SEARCH_EVENT, onOpenMobileSearch);
    };
  }, [isHome]);

  const handleMobileSearchPress = () => {
    if (isHome) {
      triggerManualSearch();
      return;
    }
    setMobileSearchOpen((open) => !open);
  };

  return (
    <>
      <SearchShortcut />
      <div className={`navbar__inner ${styles.inner ?? ""}`}>
        <div
          className={`${ThemeClassNames.layout.navbar.containerLeft} navbar__items ${styles.left ?? ""}`}
        >
          <NavbarLogo />
          <div className={styles.desktopLinks}>
            <NavbarItems items={leftItems} />
          </div>
        </div>

        <div
          className={`${ThemeClassNames.layout.navbar.containerRight} navbar__items navbar__items--right ${styles.right ?? ""}`}
        >
          {!isHome && (
            <div ref={desktopSearchRef} className={styles.desktopSearch}>
              <Icon icon={Search} size="sm" className={styles.searchGlyph} />
              <SearchBar />
            </div>
          )}

          <NavbarColorModeToggle />

          <button
            ref={mobileSearchBtnRef}
            type="button"
            className={`clean-btn manual-nav-icon manual-mobile-search-btn ${styles.mobileSearchBtn ?? ""}`}
            onClick={handleMobileSearchPress}
            aria-label={
              !isHome && mobileSearchOpen ? closeSearchLabel : searchLabel
            }
            aria-expanded={!isHome ? mobileSearchOpen : undefined}
          >
            <Icon icon={!isHome && mobileSearchOpen ? X : Search} size="md" />
          </button>

          {!mobileSidebar.disabled && <NavbarMobileSidebarToggle />}
        </div>
      </div>

      {!isHome && mobileSearchOpen && (
        <div
          ref={mobileSearchRef}
          className={styles.mobileSearchPanel}
          // A click, not a pointerdown: closing early would send the tap to the page below.
          onClick={(event) => {
            if (event.target === event.currentTarget) {
              setMobileSearchOpen(false);
            }
          }}
        >
          <div className={styles.mobileSearchField}>
            <Icon
              icon={Search}
              size="sm"
              className={styles.mobileSearchGlyph}
            />
            <SearchBar />
          </div>
        </div>
      )}
    </>
  );
}
