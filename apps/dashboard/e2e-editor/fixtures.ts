/** Demo organisation for the editor harness. Values are generated the same way on every run. */

const DAY = 86_400_000;
const names: [id: string, name: string, group: string | null, status: string][] = [
  ["mon_web", "Website", "grp_1", "up"],
  ["mon_api", "Public API", "grp_1", "up"],
  ["mon_app", "Customer dashboard", "grp_1", "up"],
  ["mon_mail", "Email delivery", "grp_2", "degraded"],
  ["mon_dns", "DNS, eu-west", "grp_2", "up"],
  ["mon_db", "Primary database", "grp_2", "up"],
  ["mon_cdn", "Image CDN", null, "up"],
  ["mon_hooks", "Webhooks", null, "up"],
];

export const groups = [
  { id: "grp_1", name: "Customer facing", description: "", position: 0, created_at: 0 },
  { id: "grp_2", name: "Infrastructure", description: "", position: 1, created_at: 0 },
];

export const monitors = names.map(([id, name, group_id, status]) => ({
  id,
  org_id: "org_1",
  name,
  description: "",
  group_id,
  tags: [],
  spec: { kind: "http" },
  settings: {},
  enabled: true,
  status,
  status_since: 0,
  last_check_at: null,
  last_latency_ms: 120,
  last_message: "",
  last_details: null,
  created_at: 0,
  updated_at: 0,
}));

export const providers = [
  ["hetzner", "Hetzner"],
  ["cloudflare", "Cloudflare"],
  ["aws", "Amazon Web Services"],
].map(([id, name]) => ({ id, name, subscribed: true, custom: false }));

const noise = (seed: number) => {
  const x = Math.sin(seed * 12.9898) * 43758.5453;
  return x - Math.floor(x);
};

export function pageData() {
  const now = Date.now();
  return {
    generated_at: now,
    monitors: Object.fromEntries(
      names.map(([id, name, , status], m) => [
        id,
        {
          id,
          name,
          status,
          latency_ms: 90 + m * 17,
          days: Array.from({ length: 365 }, (_, i) => {
            const bad = noise(m * 400 + i) > 0.975;
            return {
              date: new Date(now - (364 - i) * DAY).toISOString().slice(0, 10),
              uptime_pct: bad ? 97.2 + noise(i) * 2 : 100,
              downtime_ms: bad ? 1_900_000 : 0,
            };
          }),
          uptime: { 1: 100, 7: 99.98, 30: 99.95, 90: 99.93 - m * 0.01, 365: 99.9 },
          latency: Array.from({ length: 168 }, (_, i) => ({
            at: now - (167 - i) * 3_600_000,
            avg_ms: 90 + m * 22 + Math.sin(i / 5 + m) * 18 + noise(i + m * 9) * 14,
          })),
        },
      ]),
    ),
    incidents: [
      {
        id: "inc_1",
        title: "Delayed password reset emails",
        status: "resolved",
        severity: "minor",
        started_at: now - 3 * DAY,
        resolved_at: now - 3 * DAY + 5_400_000,
        monitors: ["mon_mail"],
        updates: [
          { status: "resolved", message: "All queued emails have been sent.", at: now - 3 * DAY + 5_400_000 },
          { status: "investigating", message: "Emails arrive up to 20 minutes late.", at: now - 3 * DAY },
        ],
      },
    ],
    maintenance: [
      {
        id: "mnt_1",
        title: "Database upgrade",
        description: "Sign-in may fail for up to two minutes.",
        status: "scheduled",
        starts_at: now + 2 * DAY,
        ends_at: now + 2 * DAY + 3_600_000,
        monitors: ["mon_db"],
      },
    ],
    announcements: [],
    plugin_blocks: {},
  };
}

const refs = (...ids: string[]) => ids.map((id) => ({ id, label: "", description: "" }));

export const demoLayout = () => ({
  version: 1,
  settings: { title: "Acme status", description: "Live status of Acme services." },
  sections: [
    {
      id: "top",
      name: "Header",
      columns: [
        {
          id: "top_c",
          span: 12,
          blocks: [
            {
              id: "header",
              type: "header",
              props: {
                title: "Acme",
                links: [{ label: "Support", url: "https://acme.example/support" }],
                show_subscribe: true,
              },
            },
          ],
        },
      ],
    },
    {
      id: "status",
      columns: [{ id: "status_c", span: 12, blocks: [{ id: "overall", type: "overall_status", props: {} }] }],
    },
    {
      id: "services",
      name: "Services",
      columns: [
        {
          id: "services_c",
          span: 12,
          blocks: [
            {
              id: "title",
              type: "heading",
              props: { text: "Services", level: 2 },
              style: { margin_bottom: 8 },
            },
            {
              id: "intro",
              type: "text",
              props: { markdown: "Checked every minute from **three locations**." },
            },
            {
              id: "list",
              type: "monitor_list",
              props: { monitors: refs("mon_web", "mon_api", "mon_app", "mon_mail") },
            },
          ],
        },
      ],
    },
    {
      id: "split",
      name: "Incidents and maintenance",
      columns: [
        {
          id: "left",
          span: 6,
          blocks: [{ id: "history", type: "incident_history", props: { title: "Past incidents", days: 7 } }],
        },
        {
          id: "right",
          span: 6,
          blocks: [{ id: "maintenance", type: "maintenance", props: { title: "Scheduled maintenance" } }],
        },
      ],
    },
    {
      id: "bottom",
      columns: [
        {
          id: "bottom_c",
          span: 12,
          blocks: [{ id: "footer", type: "footer", props: { text: "© Acme Ltd" } }],
        },
      ],
    },
  ],
});
