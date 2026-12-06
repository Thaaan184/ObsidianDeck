ALTER TABLE servers ADD COLUMN public_address TEXT;
ALTER TABLE servers ADD COLUMN bedrock_enabled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE servers ADD COLUMN bedrock_port INTEGER NOT NULL DEFAULT 19132;
ALTER TABLE servers ADD COLUMN bedrock_public_address TEXT;

CREATE TABLE IF NOT EXISTS installed_content (
    id TEXT PRIMARY KEY NOT NULL,
    server_id TEXT NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
    source TEXT NOT NULL,
    project_id TEXT,
    version_id TEXT,
    name TEXT NOT NULL,
    file_name TEXT NOT NULL,
    content_type TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    installed_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_installed_content_server ON installed_content(server_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_installed_content_server_file ON installed_content(server_id, file_name);
