export function relayProvenance(
  channel: string | undefined,
  attribution: string | undefined,
) {
  if (!channel || !attribution) return channel || attribution;

  // The wire attribution repeats the relay name to stand on its own.
  const role = attribution.match(
    /^relayed by .+, ((?:which made|which raised|working on) [GRT]-\d+|which proposed it)$/su,
  )?.[1];
  return role && /^\u2068?(?:in chat, )?relayed by /u.test(channel)
    ? `${channel}, ${role}`
    : `${channel} · ${attribution}`;
}
