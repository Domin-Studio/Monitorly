-- One portable schema for SQLite, PostgreSQL, MySQL and MariaDB.
-- {{TEXT}}, {{BLOB}}, {{DOUBLE}}, {{ROWID}} and {{ENGINE}} are replaced per dialect.
-- Timestamps are Unix milliseconds. Booleans are 0 or 1. JSON is stored as text.

CREATE TABLE settings (
  name VARCHAR(64) NOT NULL PRIMARY KEY,
  value {{TEXT}} NOT NULL
){{ENGINE}};

CREATE TABLE users (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  email VARCHAR(254) NOT NULL UNIQUE,
  name VARCHAR(120) NOT NULL,
  password_hash VARCHAR(255) NOT NULL,
  external_id VARCHAR(255),
  email_verified BIGINT NOT NULL,
  totp_secret {{TEXT}},
  totp_enabled BIGINT NOT NULL,
  totp_last_step BIGINT NOT NULL,
  instance_admin BIGINT NOT NULL,
  disabled BIGINT NOT NULL,
  timezone VARCHAR(64) NOT NULL,
  failed_logins BIGINT NOT NULL,
  locked_until BIGINT NOT NULL,
  created_at BIGINT NOT NULL,
  last_login_at BIGINT
){{ENGINE}};
CREATE UNIQUE INDEX users_external ON users (external_id);

CREATE TABLE recovery_codes (
  user_id VARCHAR(40) NOT NULL,
  code_hash VARCHAR(64) NOT NULL,
  PRIMARY KEY (user_id, code_hash)
){{ENGINE}};

CREATE TABLE sessions (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  token_hash VARCHAR(64) NOT NULL UNIQUE,
  user_id VARCHAR(40) NOT NULL,
  ip VARCHAR(64) NOT NULL,
  user_agent VARCHAR(300) NOT NULL,
  created_at BIGINT NOT NULL,
  last_seen_at BIGINT NOT NULL,
  expires_at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX sessions_user ON sessions (user_id);

-- Single-use links: e-mail verification and password reset.
CREATE TABLE user_links (
  token_hash VARCHAR(64) NOT NULL PRIMARY KEY,
  user_id VARCHAR(40) NOT NULL,
  purpose VARCHAR(16) NOT NULL,
  expires_at BIGINT NOT NULL
){{ENGINE}};

CREATE TABLE orgs (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  name VARCHAR(120) NOT NULL,
  slug VARCHAR(80) NOT NULL UNIQUE,
  settings {{TEXT}} NOT NULL,
  created_at BIGINT NOT NULL
){{ENGINE}};

CREATE TABLE members (
  org_id VARCHAR(40) NOT NULL,
  user_id VARCHAR(40) NOT NULL,
  role VARCHAR(16) NOT NULL,
  joined_at BIGINT NOT NULL,
  PRIMARY KEY (org_id, user_id)
){{ENGINE}};
CREATE INDEX members_user ON members (user_id);

CREATE TABLE invitations (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  email VARCHAR(254) NOT NULL,
  role VARCHAR(16) NOT NULL,
  token_hash VARCHAR(64) NOT NULL UNIQUE,
  invited_by VARCHAR(120) NOT NULL,
  created_at BIGINT NOT NULL,
  expires_at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX invitations_org ON invitations (org_id);

CREATE TABLE api_tokens (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  user_id VARCHAR(40) NOT NULL,
  name VARCHAR(120) NOT NULL,
  prefix VARCHAR(24) NOT NULL,
  token_hash VARCHAR(64) NOT NULL UNIQUE,
  scopes {{TEXT}} NOT NULL,
  created_at BIGINT NOT NULL,
  expires_at BIGINT,
  last_used_at BIGINT
){{ENGINE}};
CREATE INDEX api_tokens_org ON api_tokens (org_id);

CREATE TABLE audit_log (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40),
  at BIGINT NOT NULL,
  actor VARCHAR(254) NOT NULL,
  action VARCHAR(64) NOT NULL,
  target VARCHAR(255) NOT NULL,
  ip VARCHAR(64) NOT NULL,
  details {{TEXT}} NOT NULL
){{ENGINE}};
CREATE INDEX audit_org ON audit_log (org_id, id);

CREATE TABLE secrets (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  name VARCHAR(120) NOT NULL,
  description VARCHAR(500) NOT NULL,
  source VARCHAR(8) NOT NULL,
  value {{TEXT}} NOT NULL,
  monitor_id VARCHAR(40),
  version BIGINT NOT NULL,
  created_at BIGINT NOT NULL,
  updated_at BIGINT NOT NULL,
  last_used_at BIGINT
){{ENGINE}};
CREATE UNIQUE INDEX secrets_name ON secrets (org_id, name);

CREATE TABLE monitor_groups (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  name VARCHAR(120) NOT NULL,
  description VARCHAR(500) NOT NULL,
  position BIGINT NOT NULL,
  created_at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX groups_org ON monitor_groups (org_id);

CREATE TABLE monitors (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  group_id VARCHAR(40),
  name VARCHAR(160) NOT NULL,
  description VARCHAR(2000) NOT NULL,
  kind VARCHAR(24) NOT NULL,
  tags {{TEXT}} NOT NULL,
  spec {{TEXT}} NOT NULL,
  settings {{TEXT}} NOT NULL,
  enabled BIGINT NOT NULL,
  status VARCHAR(16) NOT NULL,
  status_since BIGINT NOT NULL,
  last_check_at BIGINT,
  last_latency_ms {{DOUBLE}},
  last_message VARCHAR(500) NOT NULL,
  last_details {{TEXT}} NOT NULL,
  signing_secret {{TEXT}},
  created_at BIGINT NOT NULL,
  updated_at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX monitors_org ON monitors (org_id, id);

CREATE TABLE location_states (
  monitor_id VARCHAR(40) NOT NULL,
  location VARCHAR(40) NOT NULL,
  status VARCHAR(16) NOT NULL,
  failures BIGINT NOT NULL,
  successes BIGINT NOT NULL,
  last_check_at BIGINT,
  last_latency_ms {{DOUBLE}},
  last_message VARCHAR(500) NOT NULL,
  PRIMARY KEY (monitor_id, location)
){{ENGINE}};

-- Raw results. The primary key is the access path, so rows of one monitor are stored together.
CREATE TABLE check_results (
  monitor_id VARCHAR(40) NOT NULL,
  at BIGINT NOT NULL,
  location VARCHAR(40) NOT NULL,
  status BIGINT NOT NULL,
  latency_ms {{DOUBLE}},
  failure VARCHAR(16),
  message VARCHAR(500) NOT NULL,
  details {{TEXT}} NOT NULL,
  PRIMARY KEY (monitor_id, at, location)
){{ROWID}}{{ENGINE}};
CREATE INDEX results_at ON check_results (at);

-- Aggregates maintained while results are written. bucket_secs is 3600 or 86400.
CREATE TABLE rollups (
  monitor_id VARCHAR(40) NOT NULL,
  bucket_secs BIGINT NOT NULL,
  at BIGINT NOT NULL,
  location VARCHAR(40) NOT NULL,
  checks BIGINT NOT NULL,
  failures BIGINT NOT NULL,
  measured BIGINT NOT NULL,
  sum_ms {{DOUBLE}} NOT NULL,
  min_ms {{DOUBLE}},
  max_ms {{DOUBLE}},
  PRIMARY KEY (monitor_id, bucket_secs, at, location)
){{ROWID}}{{ENGINE}};
CREATE INDEX rollups_at ON rollups (bucket_secs, at);

CREATE TABLE status_periods (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  monitor_id VARCHAR(40) NOT NULL,
  status VARCHAR(16) NOT NULL,
  started_at BIGINT NOT NULL,
  ended_at BIGINT,
  reason VARCHAR(500) NOT NULL,
  failure VARCHAR(16),
  provider_incident_id VARCHAR(40)
){{ENGINE}};
CREATE INDEX periods_monitor ON status_periods (monitor_id, started_at);

CREATE TABLE heartbeat_tokens (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  monitor_id VARCHAR(40) NOT NULL,
  prefix VARCHAR(24) NOT NULL,
  token_hash VARCHAR(64) NOT NULL UNIQUE,
  created_at BIGINT NOT NULL,
  last_used_at BIGINT,
  expires_at BIGINT
){{ENGINE}};
CREATE INDEX hb_tokens_monitor ON heartbeat_tokens (monitor_id);

CREATE TABLE heartbeats (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  monitor_id VARCHAR(40) NOT NULL,
  phase VARCHAR(8) NOT NULL,
  at BIGINT NOT NULL,
  duration_ms BIGINT,
  exit_code BIGINT,
  message VARCHAR(500) NOT NULL,
  metadata {{TEXT}} NOT NULL,
  ip VARCHAR(64) NOT NULL,
  user_agent VARCHAR(300) NOT NULL,
  signed BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX heartbeats_monitor ON heartbeats (monitor_id, at);

CREATE TABLE agents (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  name VARCHAR(120) NOT NULL,
  location VARCHAR(120) NOT NULL,
  enabled BIGINT NOT NULL,
  token_hash VARCHAR(64) NOT NULL UNIQUE,
  info {{TEXT}} NOT NULL,
  last_ip VARCHAR(64) NOT NULL,
  last_seen_at BIGINT,
  last_metrics {{TEXT}},
  created_at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX agents_org ON agents (org_id);

CREATE TABLE agent_metrics (
  agent_id VARCHAR(40) NOT NULL,
  at BIGINT NOT NULL,
  metrics {{TEXT}} NOT NULL,
  PRIMARY KEY (agent_id, at)
){{ROWID}}{{ENGINE}};
CREATE INDEX agent_metrics_at ON agent_metrics (at);

CREATE TABLE events (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  kind VARCHAR(32) NOT NULL,
  monitor_id VARCHAR(40),
  at BIGINT NOT NULL,
  body {{TEXT}} NOT NULL
){{ENGINE}};
CREATE INDEX events_org ON events (org_id, id);

CREATE TABLE incidents (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  title VARCHAR(255) NOT NULL,
  status VARCHAR(16) NOT NULL,
  severity VARCHAR(16) NOT NULL,
  origin VARCHAR(16) NOT NULL,
  cause VARCHAR(1000) NOT NULL,
  monitor_ids {{TEXT}} NOT NULL,
  page_ids {{TEXT}} NOT NULL,
  -- Set while an automatic incident is open, so one problem can never open two incidents.
  open_key VARCHAR(80) UNIQUE,
  started_at BIGINT NOT NULL,
  acknowledged_at BIGINT,
  acknowledged_by VARCHAR(254),
  resolved_at BIGINT,
  created_at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX incidents_org ON incidents (org_id, started_at);

CREATE TABLE incident_updates (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  incident_id VARCHAR(40) NOT NULL,
  status VARCHAR(16) NOT NULL,
  message {{TEXT}} NOT NULL,
  public BIGINT NOT NULL,
  author VARCHAR(254) NOT NULL,
  at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX updates_incident ON incident_updates (incident_id);

CREATE TABLE maintenance (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  title VARCHAR(255) NOT NULL,
  description {{TEXT}} NOT NULL,
  status VARCHAR(16) NOT NULL,
  starts_at BIGINT NOT NULL,
  ends_at BIGINT NOT NULL,
  recurrence VARCHAR(16) NOT NULL,
  timezone VARCHAR(64) NOT NULL,
  planned_start BIGINT NOT NULL,
  planned_end BIGINT NOT NULL,
  repeat_day BIGINT NOT NULL,
  origin VARCHAR(16) NOT NULL,
  monitor_ids {{TEXT}} NOT NULL,
  page_ids {{TEXT}} NOT NULL,
  notify_subscribers BIGINT NOT NULL,
  created_at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX maintenance_org ON maintenance (org_id, starts_at);

CREATE TABLE channels (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  name VARCHAR(120) NOT NULL,
  kind VARCHAR(80) NOT NULL,
  config {{TEXT}} NOT NULL,
  enabled BIGINT NOT NULL,
  allow_private BIGINT NOT NULL,
  created_at BIGINT NOT NULL,
  last_success_at BIGINT,
  last_error VARCHAR(500)
){{ENGINE}};
CREATE INDEX channels_org ON channels (org_id);

CREATE TABLE rules (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  name VARCHAR(120) NOT NULL,
  enabled BIGINT NOT NULL,
  config {{TEXT}} NOT NULL,
  created_at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX rules_org ON rules (org_id);

-- Durable outbox. dedupe_key makes every alert idempotent, also across restarts.
CREATE TABLE deliveries (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  dedupe_key VARCHAR(200) NOT NULL UNIQUE,
  org_id VARCHAR(40) NOT NULL,
  channel_id VARCHAR(40) NOT NULL,
  rule_id VARCHAR(40),
  subject VARCHAR(120) NOT NULL,
  event_kind VARCHAR(32) NOT NULL,
  title VARCHAR(300) NOT NULL,
  body {{TEXT}} NOT NULL,
  -- Seconds until the next reminder; 0 for none.
  repeat_secs BIGINT NOT NULL,
  group_secs BIGINT NOT NULL,
  status VARCHAR(12) NOT NULL,
  attempts BIGINT NOT NULL,
  last_error VARCHAR(500),
  created_at BIGINT NOT NULL,
  not_before BIGINT NOT NULL,
  sent_at BIGINT
){{ENGINE}};
CREATE INDEX deliveries_due ON deliveries (status, not_before);
CREATE INDEX deliveries_org ON deliveries (org_id, id);
CREATE INDEX deliveries_subject ON deliveries (org_id, subject);

CREATE TABLE status_pages (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  name VARCHAR(120) NOT NULL,
  slug VARCHAR(80) NOT NULL UNIQUE,
  custom_domain VARCHAR(253) UNIQUE,
  domain_verified BIGINT NOT NULL,
  domain_token VARCHAR(64) NOT NULL,
  access VARCHAR(12) NOT NULL,
  password_hash VARCHAR(255),
  indexable BIGINT NOT NULL,
  draft {{TEXT}} NOT NULL,
  draft_updated_at BIGINT NOT NULL,
  published_version BIGINT,
  published_at BIGINT,
  created_at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX pages_org ON status_pages (org_id);

CREATE TABLE status_page_versions (
  page_id VARCHAR(40) NOT NULL,
  version BIGINT NOT NULL,
  layout {{TEXT}} NOT NULL,
  note VARCHAR(500) NOT NULL,
  author VARCHAR(254) NOT NULL,
  created_at BIGINT NOT NULL,
  PRIMARY KEY (page_id, version)
){{ENGINE}};

CREATE TABLE subscribers (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  page_id VARCHAR(40) NOT NULL,
  email VARCHAR(254) NOT NULL,
  token_hash VARCHAR(64) NOT NULL UNIQUE,
  confirmed BIGINT NOT NULL,
  created_at BIGINT NOT NULL
){{ENGINE}};
CREATE UNIQUE INDEX subscribers_email ON subscribers (page_id, email);

CREATE TABLE assets (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  name VARCHAR(200) NOT NULL,
  content_type VARCHAR(80) NOT NULL,
  size BIGINT NOT NULL,
  data {{BLOB}} NOT NULL,
  created_at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX assets_org ON assets (org_id);

-- The body is the theme of a status page layout as JSON.
CREATE TABLE themes (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  name VARCHAR(80) NOT NULL,
  body {{TEXT}} NOT NULL,
  created_at BIGINT NOT NULL,
  updated_at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX themes_org ON themes (org_id);

CREATE TABLE custom_providers (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  name VARCHAR(120) NOT NULL,
  website VARCHAR(500) NOT NULL,
  format VARCHAR(16) NOT NULL,
  url VARCHAR(2000) NOT NULL,
  mapping {{TEXT}} NOT NULL,
  hook_hash VARCHAR(64) UNIQUE,
  created_at BIGINT NOT NULL
){{ENGINE}};

CREATE TABLE provider_subscriptions (
  org_id VARCHAR(40) NOT NULL,
  provider_id VARCHAR(80) NOT NULL,
  notify BIGINT NOT NULL,
  filters {{TEXT}} NOT NULL,
  PRIMARY KEY (org_id, provider_id)
){{ENGINE}};

CREATE TABLE provider_state (
  provider_id VARCHAR(80) NOT NULL PRIMARY KEY,
  last_fetched_at BIGINT,
  last_error VARCHAR(500)
){{ENGINE}};

CREATE TABLE provider_incidents (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  provider_id VARCHAR(80) NOT NULL,
  kind VARCHAR(16) NOT NULL,
  state VARCHAR(16) NOT NULL,
  starts_at BIGINT NOT NULL,
  ends_at BIGINT,
  updated_at BIGINT NOT NULL,
  body {{TEXT}} NOT NULL
){{ENGINE}};
CREATE INDEX provider_incidents_time ON provider_incidents (provider_id, starts_at);

CREATE TABLE automations (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  org_id VARCHAR(40) NOT NULL,
  name VARCHAR(120) NOT NULL,
  enabled BIGINT NOT NULL,
  config {{TEXT}} NOT NULL,
  hook_hash VARCHAR(64) UNIQUE,
  last_run_at BIGINT,
  created_at BIGINT NOT NULL
){{ENGINE}};
CREATE INDEX automations_org ON automations (org_id);

CREATE TABLE automation_runs (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  automation_id VARCHAR(40) NOT NULL,
  at BIGINT NOT NULL,
  success BIGINT NOT NULL,
  cause VARCHAR(300) NOT NULL,
  steps {{TEXT}} NOT NULL
){{ENGINE}};
CREATE INDEX runs_automation ON automation_runs (automation_id, id);

CREATE TABLE plugins (
  id VARCHAR(80) NOT NULL PRIMARY KEY,
  version VARCHAR(40) NOT NULL,
  enabled BIGINT NOT NULL,
  trust VARCHAR(16) NOT NULL,
  manifest {{TEXT}} NOT NULL,
  granted {{TEXT}} NOT NULL,
  settings {{TEXT}} NOT NULL,
  package {{BLOB}} NOT NULL,
  last_error VARCHAR(500),
  installed_at BIGINT NOT NULL,
  updated_at BIGINT NOT NULL
){{ENGINE}};

CREATE TABLE plugin_storage (
  plugin_id VARCHAR(80) NOT NULL,
  name VARCHAR(200) NOT NULL,
  value {{TEXT}} NOT NULL,
  PRIMARY KEY (plugin_id, name)
){{ENGINE}};

CREATE TABLE plugin_logs (
  id VARCHAR(40) NOT NULL PRIMARY KEY,
  plugin_id VARCHAR(80) NOT NULL,
  at BIGINT NOT NULL,
  level VARCHAR(8) NOT NULL,
  message VARCHAR(2000) NOT NULL
){{ENGINE}};
CREATE INDEX plugin_logs_plugin ON plugin_logs (plugin_id, id);
