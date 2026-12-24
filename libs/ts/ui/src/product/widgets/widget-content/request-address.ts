// No "use client": server pages build these links too.
type Addressed = { id: string; target: { href: string } };

export function requestAddress(request: Addressed) {
  const { href } = request.target;
  const fragmentStart = href.indexOf("#");
  const address = fragmentStart < 0 ? href : href.slice(0, fragmentStart);
  const fragment = fragmentStart < 0 ? "" : href.slice(fragmentStart);
  const queryStart = address.indexOf("?");
  const path = queryStart < 0 ? address : address.slice(0, queryStart);
  const query = queryStart < 0 ? "" : address.slice(queryStart + 1);
  // Decode keys for comparison while keeping the other parameters as supplied.
  const parameters = query
    .split("&")
    .filter(
      (entry) => entry && !new URLSearchParams(`?${entry}`).has("request"),
    );
  parameters.push(`request=${encodeURIComponent(request.id)}`);
  return `${path}?${parameters.join("&")}${fragment}`;
}
