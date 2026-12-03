import {
  ChevronLeft,
  House,
  Inbox,
  Layers,
  Newspaper,
  UserRound,
} from "lucide-react";
import type { ReactNode } from "react";
import { AppShell, type AppShellItem } from "../../blocks/shell/app-shell";
import { Link } from "../../primitives/link";
import { Icon } from "../../icon";
import appShellStage from "../../blocks/shell/app-shell/app-shell-stories.module.css";
import styles from "./markdown-view-phone-shell.module.css";

export const phoneTabs: readonly AppShellItem[] = [
  { id: "Home", label: "Home", icon: House },
  {
    id: "Inbox",
    label: "Inbox",
    icon: Inbox,
    count: 3,
    description: "3 waiting on you",
  },
  { id: "Feed", label: "Feed", icon: Newspaper },
  { id: "Spaces", label: "Spaces", icon: Layers },
  { id: "Me", label: "Me", icon: UserRound },
];

export function BackOnlyPhoneStoryShell({
  back,
  href,
  onBack,
  tabs = phoneTabs,
  children,
}: {
  back: string;
  tabs?: readonly AppShellItem[];
  children: ReactNode;
} & ({ href: string; onBack?: never } | { onBack: () => void; href?: never })) {
  const label = (
    <>
      <Icon icon={ChevronLeft} className={styles.chevron} />
      {back}
    </>
  );

  return (
    <AppShell
      className={appShellStage.stage}
      areas={[]}
      phoneTabs={tabs.map((tab) => ({
        ...tab,
        current: tab.id === "Spaces",
      }))}
      breadcrumb={null}
      phoneIdentity={() => null}
      search={() => null}
      back={
        href === undefined ? (
          <button type="button" className={styles.back} onClick={onBack}>
            {label}
          </button>
        ) : (
          <Link className={styles.back} href={href}>
            {label}
          </Link>
        )
      }
    >
      {children}
    </AppShell>
  );
}
