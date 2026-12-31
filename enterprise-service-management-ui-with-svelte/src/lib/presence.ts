// When the case page may tell the service that the person is looking at a case.
// Each post is a request, and a request renews the sign-in session, so an open
// tab that nobody is using must fall silent or idle sign-out never happens.

/** How often presence is posted while the page is in use. */
export const PRESENCE_EVERY_MS = 20_000;
/** Without input for this long, posting stops until the person is back. */
export const PRESENCE_IDLE_MS = 3 * 60_000;

export const presenceDue = (
  now: number,
  lastInput: number,
  hidden: boolean,
): boolean => !hidden && now - lastInput < PRESENCE_IDLE_MS;
