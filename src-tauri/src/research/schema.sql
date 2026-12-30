PRAGMA journal_mode=WAL;
CREATE TABLE IF NOT EXISTS projects(id TEXT PRIMARY KEY,name TEXT NOT NULL,root TEXT UNIQUE,description TEXT,archived INTEGER);
CREATE TABLE IF NOT EXISTS assets(id TEXT UNIQUE,path TEXT UNIQUE,name TEXT,kind TEXT,size INTEGER,modified INTEGER,
 tags TEXT DEFAULT '',favorite INTEGER DEFAULT 0,origin TEXT,external TEXT,present INTEGER DEFAULT 1,indexed INTEGER DEFAULT 0);
CREATE TABLE IF NOT EXISTS memberships(project TEXT,asset TEXT,manual INTEGER,PRIMARY KEY(project,asset));
CREATE INDEX IF NOT EXISTS membership_asset ON memberships(asset);
CREATE VIRTUAL TABLE IF NOT EXISTS asset_fts USING fts5(body,tokenize='trigram');
CREATE TABLE IF NOT EXISTS sessions(workspace TEXT PRIMARY KEY,project TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS project_workspaces(workspace TEXT PRIMARY KEY,root TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS research_runs (
 id TEXT PRIMARY KEY, workspace TEXT NOT NULL, project TEXT NOT NULL,
 prompt TEXT NOT NULL, started INTEGER DEFAULT(unixepoch()), finished INTEGER,
 status TEXT DEFAULT 'running', steps TEXT DEFAULT '[]', files TEXT DEFAULT '[]',
 declarations TEXT DEFAULT '[]', message TEXT DEFAULT ''
);
CREATE UNIQUE INDEX IF NOT EXISTS active_run ON research_runs(workspace) WHERE status='running';
CREATE TABLE IF NOT EXISTS artifacts (
 id TEXT PRIMARY KEY, workspace TEXT NOT NULL, stem TEXT NOT NULL, archived INTEGER DEFAULT 0,
 UNIQUE(workspace,stem)
);
CREATE TABLE IF NOT EXISTS artifact_versions (
 id TEXT PRIMARY KEY, artifact TEXT REFERENCES artifacts(id), run TEXT REFERENCES research_runs(id),
 version INTEGER NOT NULL, title TEXT NOT NULL, kind TEXT NOT NULL, files TEXT NOT NULL,
 details TEXT NOT NULL, parent TEXT, UNIQUE(artifact,version)
);
CREATE TABLE IF NOT EXISTS chat_history(workspace TEXT PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS run_reads(
 run TEXT, asset TEXT, start INTEGER, original TEXT, excerpt TEXT,
 PRIMARY KEY(run,asset,start)
);
CREATE TABLE IF NOT EXISTS inventory(project TEXT,rel TEXT,path TEXT,id TEXT,kind TEXT,size INTEGER,stamp INTEGER,visible INTEGER,summary TEXT,PRIMARY KEY(project,rel));
CREATE INDEX IF NOT EXISTS inventory_id ON inventory(id);
CREATE INDEX IF NOT EXISTS inventory_path ON inventory(path);
CREATE TABLE IF NOT EXISTS policies(project TEXT PRIMARY KEY,body TEXT);
CREATE TABLE IF NOT EXISTS edits(project TEXT,before TEXT,after TEXT,label TEXT,created INTEGER DEFAULT(unixepoch()));
CREATE TABLE IF NOT EXISTS reviews(project TEXT PRIMARY KEY,body TEXT);
CREATE TABLE IF NOT EXISTS analyzed(project TEXT,mode TEXT,rel TEXT,stamp INTEGER,PRIMARY KEY(project,mode,rel));
CREATE TABLE IF NOT EXISTS imports(path TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS resource_write_access(
 workspace TEXT PRIMARY KEY, run TEXT NOT NULL, mode TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS program_members(
 project TEXT NOT NULL, parent TEXT NOT NULL, child TEXT NOT NULL,
 PRIMARY KEY(project,child), CHECK(parent<>child)
);
CREATE INDEX IF NOT EXISTS program_parent ON program_members(project,parent);
CREATE TABLE IF NOT EXISTS run_baselines(run TEXT PRIMARY KEY,root TEXT NOT NULL,files TEXT NOT NULL);
CREATE TRIGGER IF NOT EXISTS expire_baseline AFTER UPDATE OF status ON research_runs
 WHEN NEW.status<>'running' BEGIN DELETE FROM run_baselines WHERE run=NEW.id; END;
