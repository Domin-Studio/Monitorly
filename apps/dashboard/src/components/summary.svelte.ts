import { api } from "../lib/api";
import { Resource } from "../lib/resource.svelte";
import { session } from "../lib/session.svelte";
import type { Incident, Monitor, Page } from "../lib/types";

/** Problem counts next to the navigation entries. */
export function statusSummary() {
  const resource = new Resource(
    async (signal) => {
      const base = session.base;
      const [down, open] = await Promise.all([
        api.get<Page<Monitor>>(`${base}/monitors`, { status: "down", limit: 200 }, { signal }),
        api.get<Page<Incident>>(`${base}/incidents`, { state: "open", limit: 200 }, { signal }),
      ]);
      return { down: down.data.length, incidents: open.data.length };
    },
    {
      collections: ["monitors", "incidents"],
      when: (message) => message.type === "event",
    },
  );
  return {
    get down() {
      return resource.data?.down ?? 0;
    },
    get incidents() {
      return resource.data?.incidents ?? 0;
    },
  };
}
