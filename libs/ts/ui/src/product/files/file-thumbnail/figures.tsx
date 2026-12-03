const figure = /(\bv\d+(?:\.\d+)*|[$+]?\d[\d,.:]*%?)/u;

export function Figures({
  text,
  className,
}: {
  text: string;
  className?: string;
}) {
  return text.split(figure).map((part, index) =>
    index % 2 ? (
      <span key={index} className={className}>
        {part}
      </span>
    ) : (
      part
    ),
  );
}
