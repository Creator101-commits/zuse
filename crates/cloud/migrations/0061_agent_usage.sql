CREATE TABLE IF NOT EXISTS zuse_cloud_agent_usage_sessions (
  workspace_id text NOT NULL REFERENCES api_cloud_workspaces(workspace_id) ON DELETE CASCADE,
  session_id text NOT NULL,
  partial boolean NOT NULL,
  encrypted_title text,
  updated_at bigint NOT NULL,
  PRIMARY KEY(workspace_id, session_id)
);
CREATE TABLE IF NOT EXISTS zuse_cloud_agent_usage_records (
  workspace_id text NOT NULL,
  session_id text NOT NULL,
  record_id text NOT NULL,
  started_at bigint NOT NULL,
  ended_at bigint NOT NULL,
  record jsonb NOT NULL,
  PRIMARY KEY(workspace_id, session_id, record_id),
  FOREIGN KEY(workspace_id, session_id)
    REFERENCES zuse_cloud_agent_usage_sessions(workspace_id, session_id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS zuse_cloud_agent_usage_records_date
  ON zuse_cloud_agent_usage_records(workspace_id, started_at);
DO $grants$
DECLARE schema_name text := current_schema(); app_role text;
BEGIN
 app_role := CASE schema_name WHEN 'zuse_staging' THEN 'zuse_cloud_staging' WHEN 'zuse_production' THEN 'zuse_cloud_production' END;
 IF app_role IS NOT NULL AND EXISTS(SELECT 1 FROM pg_roles WHERE rolname=app_role) THEN
  EXECUTE format('GRANT SELECT,INSERT,UPDATE ON TABLE %I.zuse_cloud_agent_usage_sessions, %I.zuse_cloud_agent_usage_records TO %I',schema_name,schema_name,app_role);
 END IF;
END $grants$;
