import styles from "./spot.module.css";

export function EmptyDrawing(): React.JSX.Element {
  return (
    <>
      <path
        className={styles.water}
        d="M5 73 C19 66 37 69 48 67 C64 64 78 64 91 72 C78 80 62 84 45 84 C29 84 15 81 5 73 Z"
      />
      <path
        className={styles.waterLight}
        d="M5 73 C19 66 37 69 48 67 C64 64 78 64 91 72 C77 69 64 73 50 75 C37 77 20 73 5 73 Z"
      />
      <path
        className={styles.prop}
        d="M45 38 V12 L64 20 L51 25 V38 C60 39 67 44 69 51 C70 54 70 57 70 60 C70 70 61 77 48 77 C35 77 26 70 26 60 C26 57 26 54 27 51 C29 44 36 39 45 38 Z"
      />
      <path
        className={styles.waterLight}
        d="M27 51 H69 C70 54 70 57 70 60 H26 C26 57 26 54 27 51 Z"
      />
    </>
  );
}
