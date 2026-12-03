import { Tile } from "../../primitives/tile";
import styles from "./settings-layout.module.css";

export function SettingsOrganizationMark({
  initials,
  logo,
}: {
  initials: string;
  logo?: string;
}) {
  return (
    <Tile
      letter={initials}
      render={
        logo
          ? (props) => (
              <span {...props}>
                <img src={logo} alt="" className={styles.organizationLogo} />
              </span>
            )
          : undefined
      }
    />
  );
}
