import type { EventKind, IncidentSeverity, IncidentStatus, MaintenanceStatus, MonitorStatus } from "./types";

export const incidentStatusNames: Record<IncidentStatus, string> = {
  investigating: "Investigating",
  identified: "Identified",
  monitoring: "Monitoring",
  resolved: "Resolved",
};
export const severityNames: Record<IncidentSeverity, string> = {
  minor: "Minor",
  major: "Major",
  critical: "Critical",
};
export const maintenanceStatusNames: Record<MaintenanceStatus, string> = {
  scheduled: "Scheduled",
  in_progress: "In progress",
  completed: "Completed",
  cancelled: "Cancelled",
};
export const eventNames: Record<EventKind, string> = {
  "monitor.down": "Monitor goes down",
  "monitor.up": "Monitor recovers",
  "monitor.degraded": "Monitor is degraded",
  "certificate.expiring": "Certificate expires soon",
  "domain.expiring": "Domain expires soon",
  "heartbeat.missed": "Heartbeat is missed",
  "heartbeat.failed": "Job reports a failure",
  "agent.offline": "Agent goes offline",
  "agent.online": "Agent comes online",
  "incident.created": "Incident is opened",
  "incident.updated": "Incident is updated",
  "incident.resolved": "Incident is resolved",
  "maintenance.scheduled": "Maintenance is scheduled",
  "maintenance.started": "Maintenance starts",
  "maintenance.completed": "Maintenance ends",
  "provider.incident": "Provider reports an incident",
  "provider.maintenance": "Provider announces maintenance",
  "provider.resolved": "Provider resolves an incident",
  test: "Test",
};
/** Status mark for an entry in an event feed. */
export function eventStatus(kind: EventKind): MonitorStatus {
  if (["monitor.down", "heartbeat.missed", "heartbeat.failed", "agent.offline"].includes(kind)) return "down";
  if (
    [
      "monitor.up",
      "agent.online",
      "incident.resolved",
      "provider.resolved",
      "maintenance.completed",
    ].includes(kind)
  )
    return "up";
  if (kind.startsWith("maintenance") || kind === "provider.maintenance") return "maintenance";
  if (
    [
      "monitor.degraded",
      "certificate.expiring",
      "domain.expiring",
      "provider.incident",
      "incident.created",
    ].includes(kind)
  )
    return "degraded";
  return "pending";
}
