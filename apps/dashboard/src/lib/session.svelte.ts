import { api, isApiError, setUnauthenticatedHandler } from "./api";
import { setTimezone } from "./format";
import { live } from "./live";
import { go, route } from "./location.svelte";
import { roleAllows, type Scope } from "./permissions";
import type { Organisation, User } from "./types";

const ORG_KEY = "monitorly.org";

class SessionStore {
  user = $state<User | null>(null);
  organisations = $state<Organisation[]>([]);
  orgId = $state<string | null>(null);
  loaded = $state(false);
  connected = $state(true);
  readonly org = $derived(this.organisations.find((o) => o.id === this.orgId) ?? null);
  readonly role = $derived(this.org?.role ?? null);

  /** Path prefix for organisation resources, e.g. `/orgs/org_1`. */
  get base(): string {
    if (!this.orgId) throw new Error("No organisation is selected.");
    return `/orgs/${this.orgId}`;
  }

  can(scope: Scope): boolean {
    return roleAllows(this.role, scope);
  }

  /** Returns false when nobody is signed in. */
  async load(): Promise<boolean> {
    try {
      const me = await api.get<{ user: User; organisations: Organisation[] }>("/me", undefined, {
        allow401: true,
      });
      this.user = me.user;
      this.organisations = me.organisations;
      setTimezone(me.user.timezone);
      const wanted = this.orgId ?? localStorage.getItem(ORG_KEY);
      const org = me.organisations.find((o) => o.id === wanted) ?? me.organisations[0];
      this.orgId = org?.id ?? null;
      if (org) live.connect(org.id);
      this.loaded = true;
      return true;
    } catch (error) {
      if (!isApiError(error) || error.status !== 401) throw error;
      this.clear();
      return false;
    }
  }

  select(id: string) {
    this.orgId = id;
    localStorage.setItem(ORG_KEY, id);
    live.connect(id);
  }

  updateOrg(org: Organisation) {
    this.organisations = this.organisations.map((o) =>
      o.id === org.id ? { ...org, role: org.role ?? o.role } : o,
    );
  }

  clear() {
    this.user = null;
    this.organisations = [];
    this.orgId = null;
    this.loaded = false;
    live.disconnect();
  }

  async logout() {
    await api.post("/auth/logout", undefined, { allow401: true }).catch(() => {});
    this.clear();
    await go("/login", { force: true });
  }
}

export const session = new SessionStore();

live.onState((connected) => (session.connected = connected));

setUnauthenticatedHandler(() => {
  if (!session.user) return;
  session.clear();
  const next = route.pathname + route.search;
  void go(next === "/" ? "/login" : `/login?next=${encodeURIComponent(next)}`, {
    replace: true,
    force: true,
  });
});
