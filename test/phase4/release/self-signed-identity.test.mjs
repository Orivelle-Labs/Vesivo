import test from 'node:test';import assert from 'node:assert/strict';
import {mkdirSync,mkdtempSync,readFileSync,writeFileSync,rmSync,statSync,symlinkSync,existsSync,chmodSync,linkSync,unlinkSync} from 'node:fs';import {join,resolve} from 'node:path';
import {createIdentity,verifyIdentityFiles,readPrivateIdentityFile,privateDownloadMaterialsPath} from '../../../tools/phase4/self-signed-identity.mjs';
import {withSigningKeychain,privateProjectPath,readSearchList,registerRunnerKeychain} from '../../../tools/phase4/self-signed-keychain.mjs';
import {createSigningRun,signingFailureReason} from '../../../tools/phase4/self-signed-release.mjs';
import {pinnedSelfSignedCertificate,hash,validateSignatureDetails} from '../../../tools/phase4/integrity.mjs';
test('project-created encrypted identity has a valid purpose/key/pin and cannot overwrite its original key',t=>{
 mkdirSync('.local/phase4-test',{recursive:true,mode:0o700});const root=mkdtempSync(resolve('.local/phase4-test/identity-'));t.after(()=>rmSync(root,{recursive:true,force:true}));
 const meta=createIdentity('.local/identity',{root,subject:'Vesivo Test Code Signing'}),dir=join(root,'.local/identity');assert.equal(meta.keychainImported,false);assert.equal(meta.trustSettingsChanged,false);assert.equal(meta.privateKeyEncrypted,true);assert.equal(statSync(dir).mode&511,0o700);
 assert.equal(verifyIdentityFiles(dir).certificateSha256,meta.certificateSha256);assert.equal(statSync(join(dir,'private-key.pem')).mode&511,0o600);const original=readFileSync(join(dir,'private-key.pem'));assert.ok(original.toString().includes('ENCRYPTED PRIVATE KEY'));assert.throws(()=>createIdentity('.local/identity',{root}),/already exists/);assert.deepEqual(readFileSync(join(dir,'private-key.pem')),original);
 const cert=readFileSync(join(dir,'certificate.der'));cert[cert.length-1]^=1;writeFileSync(join(dir,'certificate.der'),cert);assert.throws(()=>verifyIdentityFiles(dir),/mismatch/);
});
test('private signing paths and keychain creation require an explicit scoped permission',async()=>{
 assert.throws(()=>privateProjectPath('/tmp/outside'),/this project/);assert.throws(()=>privateProjectPath('.git/private'),/this project/);
 await assert.rejects(withSigningKeychain({identityDirectory:'.local/absent',runDirectory:'.local/absent',allowTemporaryKeychain:false},()=>assert.fail('not called')),/Explicit permission/);
 assert.deepEqual(readSearchList('    "/project with spaces/a.keychain-db"\n    "/other/b.keychain-db"\n'),['/project with spaces/a.keychain-db','/other/b.keychain-db']);assert.throws(()=>readSearchList('unexpected unquoted metadata'));
});
test('runner signing registers only its own missing file and retains other search entries',()=>{
 const existing=['/runner/login.keychain-db','/runner/other chain.keychain-db'];
 const chain='/runner/tmp/vesivo.keychain-db';
 let entries=existing, writes=0;
 const security=(_label,args)=>{
   assert.deepEqual(args.slice(0,3),['list-keychains','-d','user']);
   if(args.length>3){
     assert.deepEqual(args.slice(3),['-s',chain,...existing]);
     entries=args.slice(4);writes++;
   }
   return {stdout:entries.map(s=>JSON.stringify(s)).join('\n')};
 };
 registerRunnerKeychain(security,chain);
 registerRunnerKeychain(security,chain);
 assert.equal(writes,1);
 for(const after of [existing,[chain]]){
   const unchanged=label=>({stdout:(label==='read-runner-search-list'?existing:after).map(s=>JSON.stringify(s)).join('\n')});
   assert.throws(()=>registerRunnerKeychain(unchanged,chain),/did not retain/);
 }
});
test('codesign failure reports a safe diagnostic without forwarding untrusted log text',()=>{
 const noise='private-input /Users/runner/example.keychain-db';
 assert.equal(signingFailureReason({status:1,stderr:noise+' errSecInternalComponent'}),'errSecInternalComponent');
 assert.equal(signingFailureReason({status:1,stderr:noise+' NO IDENTITY FOUND'}),'no identity found');
 assert.equal(signingFailureReason({status:1,stderr:noise}),'codesign exit 1');
});
test('all private identity files are checked before bounded reads and reject aliases, permissions and excessive lengths',t=>{
 mkdirSync('.local/phase4-test',{recursive:true,mode:0o700});const root=mkdtempSync(resolve('.local/phase4-test/private-read-'));t.after(()=>rmSync(root,{recursive:true,force:true}));
 const dir=join(root,'identity');mkdirSync(dir,{mode:0o700});for(const name of ['certificate.der','private-key.pem','password','identity.p12','p12-password'])writeFileSync(join(dir,name),'synthetic-private-fixture',{mode:0o600});
 assert.equal(readPrivateIdentityFile(dir,'password').toString(),'synthetic-private-fixture');
 const der=join(dir,'certificate.der'),target=join(root,'target');writeFileSync(target,'synthetic-noncertificate',{mode:0o600});unlinkSync(der);symlinkSync(target,der);assert.throws(()=>verifyIdentityFiles(dir),/unsafe/);unlinkSync(der);linkSync(target,der);assert.throws(()=>readPrivateIdentityFile(dir,'password'),/unsafe/);unlinkSync(der);writeFileSync(der,'synthetic',{mode:0o600});
 chmodSync(join(dir,'identity.p12'),0o644);assert.throws(()=>verifyIdentityFiles(dir),/unsafe/);chmodSync(join(dir,'identity.p12'),0o600);
 writeFileSync(join(dir,'p12-password'),'x'.repeat(257));assert.throws(()=>readPrivateIdentityFile(dir,'password'),/unsafe/);
});
test('run creation rejects linked or broken project ancestors before creating any output',t=>{
 mkdirSync('.local/phase4-test',{recursive:true,mode:0o700});const base=mkdtempSync(resolve('.local/phase4-test/run-boundary-'));t.after(()=>rmSync(base,{recursive:true,force:true}));
 for(const broken of [false,true]){const root=join(base,broken?'broken-root':'root'),target=join(base,broken?'missing-target':'target');mkdirSync(root);if(!broken)mkdirSync(target);symlinkSync(target,join(root,'.local'));assert.throws(()=>createSigningRun('probe',root),/without links/);assert.equal(existsSync(join(target,'phase4-self-signed')),false);}
 const root=join(base,'valid-root');mkdirSync(root);const created=createSigningRun('probe',root);assert.equal(statSync(created).mode&511,0o700);assert.throws(()=>createSigningRun('probe',root),/already exists/);
});
test('Downloads materials accept only the named owner directory and preserve an existing identity',t=>{
 mkdirSync('.local/phase4-test',{recursive:true,mode:0o700});const base=mkdtempSync(resolve('.local/phase4-test/download-materials-'));t.after(()=>rmSync(base,{recursive:true,force:true}));
 const downloadRoot=join(base,'Downloads');mkdirSync(downloadRoot,{mode:0o700});const dest=join(downloadRoot,'Vesivo-Signing-fixture');
 assert.throws(()=>privateDownloadMaterialsPath(dest,{mustExist:false})); // Fixture roots require explicit injection; production uses the OS owner's home.
 assert.equal(privateDownloadMaterialsPath(dest,{downloadRoot,mustExist:false}),dest);
 const made=createIdentity(dest,{root:downloadRoot,storage:'download',subject:'Vesivo Test Code Signing'});assert.equal(verifyIdentityFiles(dest).certificateSha256,made.certificateSha256);assert.equal(privateDownloadMaterialsPath(dest,{downloadRoot}),dest);
 assert.throws(()=>createIdentity(dest,{root:downloadRoot,storage:'download'}),/already exists/);
 for(const path of [join(base,'Vesivo-Signing-outside'),join(downloadRoot,'nested/Vesivo-Signing-invalid'),join(downloadRoot,'arbitrary'),'.local/identity'])assert.throws(()=>privateDownloadMaterialsPath(path,{downloadRoot,mustExist:false}));
 symlinkSync(dest,join(downloadRoot,'Vesivo-Signing-link'));assert.throws(()=>privateDownloadMaterialsPath(join(downloadRoot,'Vesivo-Signing-link'),{downloadRoot}),/owner-only/);
 symlinkSync(join(base,'missing'),join(downloadRoot,'Vesivo-Signing-broken'));assert.throws(()=>privateDownloadMaterialsPath(join(downloadRoot,'Vesivo-Signing-broken'),{downloadRoot,mustExist:false}),/owner-only/);
});
test('public signing pins need no repository certificate and still reject ad-hoc or absent hardened runtime',t=>{
 const pin=pinnedSelfSignedCertificate();assert.equal(pin.kind,'self-signed');assert.equal(pin.certificateSha256.length,64);
 mkdirSync('.local/phase4-test',{recursive:true,mode:0o700});const root=mkdtempSync(resolve('.local/phase4-test/pins-only-'));t.after(()=>rmSync(root,{recursive:true,force:true}));mkdirSync(join(root,'config'));const c=JSON.parse(readFileSync('config/release.json'));
 writeFileSync(join(root,'config/release.json'),JSON.stringify(c));assert.deepEqual(pinnedSelfSignedCertificate(root),pin);
 c.signing.privateKey='synthetic-disallowed-path';writeFileSync(join(root,'config/release.json'),JSON.stringify(c));assert.throws(()=>pinnedSelfSignedCertificate(root),/public signing pins/);
 const good='Identifier=app.vesivo.client\nAuthority=Vesivo Code Signing\nTeamIdentifier=not set\nCodeDirectory v=20500 flags=0x10000(runtime) hashes=1\n';
 assert.deepEqual(validateSignatureDetails(good,{kind:'self-signed',identifier:'app.vesivo.client'}),[]);assert.ok(validateSignatureDetails(good+'Signature=adhoc\n',{kind:'self-signed',identifier:'app.vesivo.client'}).length);assert.ok(validateSignatureDetails(good.replace('(runtime)','(none)'),{kind:'self-signed',identifier:'app.vesivo.client'}).length);
 assert.ok(validateSignatureDetails(good,{identifier:'app.vesivo.client',teamIdentifier:'ABCDEFGHIJ'}).length);
});
