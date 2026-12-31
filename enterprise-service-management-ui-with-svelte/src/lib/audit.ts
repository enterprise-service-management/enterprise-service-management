// The service withholds, from a reader outside a restricted department, who did
// what to its cases and, where a hash would let that be guessed, the hash.

export function auditActor(actor: string): string {
  return actor === "[restricted]" ? "Withheld" : actor;
}

export function auditDetail(detail: unknown): string {
  const text = JSON.stringify(detail);
  return text === '{"redacted":true}'
    ? "Withheld: restricted department"
    : text;
}

/** `""` is an empty chain; `null` is a hash the service withheld. */
export function tailHash(hash: string | null): string {
  if (hash === null) {
    return "Tail hash withheld: it could let someone guess a hidden entry about a restricted department. There is no checkpoint to anchor from this account.";
  }
  return hash || "(empty chain)";
}
