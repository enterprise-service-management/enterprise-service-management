// Sessions for direct OpenID Connect sign-in live in this process's memory:
// run one replica, or make the load balancer sticky.
import { MemorySessionStore, type SessionStore } from "./session-store";

let chosen: SessionStore | null = null;

export function sessions(): SessionStore {
  chosen ??= new MemorySessionStore();
  return chosen;
}
