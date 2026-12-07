ALTER TABLE servers ADD COLUMN auto_sleep_idle_minutes INTEGER NOT NULL DEFAULT 30;
ALTER TABLE servers ADD COLUMN sleep_motd TEXT NOT NULL DEFAULT '§e§lServer Sleeping
§7Click to start the server!';
ALTER TABLE servers ADD COLUMN starting_motd TEXT NOT NULL DEFAULT '§b§lServer Starting...
§7Please wait a moment and reconnect!';
ALTER TABLE servers ADD COLUMN sleep_proxy_container_id TEXT;

ALTER TABLE backup_schedules ADD COLUMN schedule_mode TEXT NOT NULL DEFAULT 'daily';
ALTER TABLE backup_schedules ADD COLUMN schedule_times TEXT NOT NULL DEFAULT '["03:00"]';
ALTER TABLE backup_schedules ADD COLUMN timezone TEXT NOT NULL DEFAULT 'Asia/Jakarta';
