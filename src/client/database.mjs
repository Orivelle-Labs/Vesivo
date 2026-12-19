import { DatabaseSync } from 'node:sqlite';
import { mkdirSync,chmodSync,openSync,closeSync,writeFileSync,readFileSync,unlinkSync } from 'node:fs';
import { join,isAbsolute } from 'node:path';
import { randomUUID } from 'node:crypto';

export class ClientDatabase {
  constructor(dataDir,{deferStartup=false}={}) {
    if(!isAbsolute(dataDir ?? '')) throw new TypeError('Absolute private data directory required');
    mkdirSync(dataDir,{recursive:true,mode:0o700});
    this.path=join(dataDir,'client.sqlite');this.lockPath=join(dataDir,'client.owner');this.token=randomUUID();
    let acquired=false;
    for(let i=0;i<2;i++) {
      try {const fd=openSync(this.lockPath,'wx',0o600);try{writeFileSync(fd,JSON.stringify({pid:process.pid,token:this.token}));}finally{closeSync(fd);}acquired=true;break;}
      catch(e){if(e.code!=='EEXIST')throw e;const owner=JSON.parse(readFileSync(this.lockPath,'utf8'));if(!Number.isSafeInteger(owner.pid)||owner.pid<1)throw Error('Invalid database owner');try{process.kill(owner.pid,0);}catch(probe){if(probe.code==='ESRCH'){unlinkSync(this.lockPath);continue;}throw probe;}throw Error('Client database already owned');}
    }
    if(!acquired)throw Error('Could not acquire client database ownership');
    try {
      this.db=new DatabaseSync(this.path);
      const version=this.db.prepare('PRAGMA user_version').get().user_version;
      if(version>2)throw Error('Newer database schema is unsupported');
      chmodSync(this.path,0o600);
      this.db.exec('PRAGMA journal_mode=WAL;PRAGMA secure_delete=ON;PRAGMA foreign_keys=ON;PRAGMA busy_timeout=5000;BEGIN IMMEDIATE;');this.starting=true;
      this.db.exec(`
      CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
      CREATE TABLE IF NOT EXISTS accounts(account_key TEXT PRIMARY KEY,binding_json TEXT NOT NULL);
      CREATE TABLE IF NOT EXISTS discovered(account_key TEXT NOT NULL,chat_id TEXT NOT NULL,chat_json TEXT NOT NULL,PRIMARY KEY(account_key,chat_id));
      CREATE TABLE IF NOT EXISTS permissions(account_key TEXT NOT NULL,chat_id TEXT NOT NULL,permission_json TEXT NOT NULL,PRIMARY KEY(account_key,chat_id));
      CREATE TABLE IF NOT EXISTS grants(grant_id TEXT PRIMARY KEY,account_key TEXT NOT NULL,grant_json TEXT NOT NULL,decision TEXT NOT NULL);
      CREATE TABLE IF NOT EXISTS usage(grant_id TEXT NOT NULL,chat_id TEXT NOT NULL,windows_used INTEGER NOT NULL DEFAULT 0,requests_used INTEGER NOT NULL DEFAULT 0,last_started_ms INTEGER,PRIMARY KEY(grant_id,chat_id));
      CREATE TABLE IF NOT EXISTS runs(run_id TEXT PRIMARY KEY,grant_id TEXT NOT NULL,account_key TEXT NOT NULL,chat_id TEXT NOT NULL,status TEXT NOT NULL,started_ms INTEGER NOT NULL,completed_ms INTEGER,requests INTEGER NOT NULL DEFAULT 0,messages INTEGER NOT NULL DEFAULT 0,error_kind TEXT);
      CREATE TABLE IF NOT EXISTS requests(request_id TEXT PRIMARY KEY,method TEXT NOT NULL,digest TEXT NOT NULL,status TEXT NOT NULL,error_kind TEXT,created_ms INTEGER NOT NULL);
      PRAGMA user_version=2;`);
      this.db.prepare("UPDATE runs SET status='interrupted',error_kind='process' WHERE status='running'").run();
      this.db.prepare("UPDATE requests SET status='interrupted',error_kind='unknown' WHERE status='started'").run();
      if(!deferStartup)this.completeStartup();
    }catch(e){this.close();throw e;}
  }
  // The product keeps this transaction open through its agent/tool migrations.
  // A failure anywhere in construction must not publish a half-upgraded schema.
  completeStartup(){if(this.starting){this.db.exec('COMMIT');this.starting=false;}}
  get(key,fallback=null){const r=this.db.prepare('SELECT value FROM settings WHERE key=?').get(key);return r?JSON.parse(r.value):fallback;}
  set(key,value){this.db.prepare('INSERT INTO settings VALUES (?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value').run(key,JSON.stringify(value));}
  transaction(fn){this.db.exec('BEGIN IMMEDIATE');try{const out=fn();this.db.exec('COMMIT');return out;}catch(e){this.db.exec('ROLLBACK');throw e;}}
  checkpoint(){this.db.exec('PRAGMA wal_checkpoint(TRUNCATE)');}
  close(){try{if(this.starting){this.db.exec('ROLLBACK');this.starting=false;}this.db?.close();}finally{this.db=null;try{if(JSON.parse(readFileSync(this.lockPath,'utf8')).token===this.token)unlinkSync(this.lockPath);}catch{}}}
}
