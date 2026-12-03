import styles from "./spot.module.css";

export function UsageLimitDrawing(): React.JSX.Element {
  return (
    <>
      <path
        className={styles.objectShade}
        d="M41 16 Q41 13 44 13 H56 Q60 13 60 17 V77 Q54 81 41 79 Z"
      />
      <path
        className={styles.object}
        d="M41 16 Q41 13 44 13 H51 V80 Q45 80 41 79 Z"
      />
      <rect
        className={styles.prop}
        x="32"
        y="22"
        width="31"
        height="8"
        rx="3"
      />
      <rect
        className={styles.objectShade}
        x="32"
        y="48"
        width="23"
        height="6"
        rx="3"
      />
      <rect
        className={styles.objectShade}
        x="32"
        y="71"
        width="23"
        height="6"
        rx="3"
      />
      {/* The water covers the submerged pole and its lower mark. */}
      <path
        className={styles.water}
        d="M4 65 C19 55 32 56 48 52 C64 47 79 53 92 64 C80 76 64 85 44 86 C26 86 13 78 4 65 Z"
      />
      <path
        className={styles.waterLight}
        d="M4 65 C19 55 32 56 48 52 C64 47 79 53 92 64 C75 59 64 60 48 63 C32 67 18 65 4 65 Z"
      />
    </>
  );
}
