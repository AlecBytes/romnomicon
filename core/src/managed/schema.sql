PRAGMA foreign_keys=ON;
BEGIN;
CREATE TABLE library(id TEXT PRIMARY KEY,version INTEGER NOT NULL,scanned INTEGER NOT NULL,dat_revision INTEGER NOT NULL);
CREATE TABLE file(id TEXT UNIQUE NOT NULL,path TEXT PRIMARY KEY,hashes TEXT NOT NULL,size INTEGER NOT NULL,modified_ns TEXT NOT NULL);
CREATE TABLE entry(id TEXT PRIMARY KEY,path TEXT UNIQUE NOT NULL REFERENCES file(path) ON UPDATE CASCADE,system TEXT NOT NULL,context TEXT NOT NULL,status TEXT NOT NULL,evidence TEXT NOT NULL,available INTEGER NOT NULL);
CREATE INDEX equivalent ON entry(system,context);
CREATE TABLE dependency(entry_id TEXT REFERENCES entry(id),position INTEGER,path TEXT REFERENCES file(path) ON UPDATE CASCADE,PRIMARY KEY(entry_id,position));
CREATE TABLE origin(entry_id TEXT REFERENCES entry(id),source TEXT,PRIMARY KEY(entry_id,source));
CREATE TABLE cache(path TEXT PRIMARY KEY,stamp TEXT NOT NULL,hashes TEXT NOT NULL);
CREATE TABLE dataset(system TEXT PRIMARY KEY,name TEXT,version TEXT,source TEXT,digest TEXT);
CREATE TABLE release(system TEXT,name TEXT,size INTEGER,crc TEXT,md5 TEXT,sha1 TEXT,sha256 TEXT);
CREATE INDEX lookup ON release(system,size);
CREATE TABLE job(id TEXT PRIMARY KEY,plan TEXT NOT NULL,completed INTEGER NOT NULL);
CREATE TABLE publication(job TEXT,path TEXT,digest TEXT,temporary TEXT,state TEXT,owner TEXT,PRIMARY KEY(job,path));
CREATE TABLE list(id TEXT PRIMARY KEY,name TEXT,art TEXT,archived INTEGER DEFAULT 0);
CREATE TABLE member(list_id TEXT REFERENCES list(id),entry_id TEXT REFERENCES entry(id),position INTEGER,PRIMARY KEY(list_id,entry_id));
COMMIT;

