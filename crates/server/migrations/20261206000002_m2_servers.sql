ALTER TABLE servers ADD COLUMN jvm_preset TEXT NOT NULL DEFAULT 'aikar';
ALTER TABLE servers ADD COLUMN custom_jvm_args TEXT NOT NULL DEFAULT '';
ALTER TABLE servers ADD COLUMN docker_image TEXT NOT NULL DEFAULT '';
ALTER TABLE servers ADD COLUMN startup_jar TEXT NOT NULL DEFAULT 'server.jar';
ALTER TABLE servers ADD COLUMN loader_version TEXT;
ALTER TABLE servers ADD COLUMN last_exit_code INTEGER;
ALTER TABLE servers ADD COLUMN last_oom_killed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE servers ADD COLUMN last_error TEXT;
