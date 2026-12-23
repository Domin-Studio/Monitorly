const irregular: Record<string, string> = {
  "analytics.exported": "Exported analytics",
  "incident.status_posted": "Posted an incident update",
  "member.role_changed": "Changed the role of a member",
  "member.invited": "Invited someone",
  "status_page.domain_verified": "Verified the domain of a status page",
  "status_page.unpublished": "Took a status page offline",
  "organisation.updated": "Changed the organisation settings",
  "organisation.deleted": "Deleted the organisation",
  "asset.uploaded": "Uploaded an image",
  "asset.deleted": "Deleted an image",
  "automation.run": "Ran an automation by hand",
};
const verbs: Record<string, string> = {
  created: "Created",
  updated: "Changed",
  deleted: "Deleted",
  removed: "Removed",
  token_rotated: "Rotated the token of",
  rotated: "Rotated",
  revealed: "Revealed",
  published: "Published",
  restored: "Restored a version of",
  acknowledged: "Acknowledged",
};
const objects: Record<string, string> = {
  api_token: "API token",
  signing_secret: "signing secret",
  heartbeat_token: "heartbeat token",
  rule: "notification rule",
  channel: "channel",
};

/** `monitor.created` becomes "Created a monitor"; unknown actions stay as they are. */
export function describeAction(action: string): string {
  if (irregular[action]) return irregular[action];
  const [object, verb] = action.split(".");
  if (!verbs[verb]) return action;
  const name = objects[object] ?? object.replaceAll("_", " ");
  if (object === "maintenance") return `${verbs[verb]} maintenance`;
  return `${verbs[verb]} ${/^[aeio]/i.test(name) ? "an" : "a"} ${name}`;
}
