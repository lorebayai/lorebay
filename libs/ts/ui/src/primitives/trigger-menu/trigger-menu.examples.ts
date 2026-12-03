export function matchesPersonName(name: string, query: string) {
  const normalizedName = name.toLowerCase();
  const prefix = query.toLowerCase().trim();
  return (
    normalizedName.startsWith(prefix) ||
    normalizedName.split(/[\s-]+/u).some((word) => word.startsWith(prefix))
  );
}
