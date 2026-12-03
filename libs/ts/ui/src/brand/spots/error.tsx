import styles from "./spot.module.css";

export function ErrorDrawing(): React.JSX.Element {
  return (
    <>
      <rect
        className={styles.objectShade}
        x="7"
        y="71"
        width="63"
        height="12"
        rx="3"
      />
      <path className={styles.object} d="M7 74 Q7 71 10 71 H66 L62 77 H7 Z" />
      <path
        className={styles.prop}
        d="M34 39 C21 39 10 44 10 51 C10 54 13 56 18 57 L23 51 C15 51 17 46 34 46 Z"
      />
      <path
        className={styles.objectShade}
        d="M20 29 H56 V71 Q56 75 38 75 Q20 75 20 71 Z"
      />
      <path className={styles.object} d="M20 29 H44 V75 Q20 76 20 71 Z" />
      <rect
        className={styles.objectShade}
        x="10"
        y="17"
        width="56"
        height="15"
        rx="3"
      />
      <path
        className={styles.object}
        d="M10 20 Q10 17 13 17 H59 Q62 17 62 20 V24 Q62 26 59 26 H10 Z"
      />
      <path
        className={styles.prop}
        d="M10 51 Q12 51 18 49 C18 53 27 55 38 54 C49 53 54 49 61 52 C71 57 62 70 71 74 C75 76 82 75 87 74 A4 4 0 0 1 88 82 C80 84 72 84 67 81 C53 74 61 64 57 60 C54 58 49 61 39 62 C24 64 10 59 10 51 Z"
      />
    </>
  );
}
