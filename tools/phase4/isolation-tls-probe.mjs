/** Project-only, offline SecTrust fixture. Never runs an SDK or changes trust. */
import {readFileSync,writeFileSync,mkdirSync,chmodSync,existsSync,lstatSync,realpathSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {join} from 'node:path';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';

const project=fileURLToPath(new URL('../../',import.meta.url));
const [mode,flag,name,...extra]=process.argv.slice(2);
if(!['prepare','check'].includes(mode)||flag!=='--run'||!/^tls-probe-[A-Za-z0-9-]{1,60}$/.test(name??'')||extra.length)throw Error('Use prepare|check --run tls-probe-<unique-name>');
const root=join(project,'.local/phase4-isolation',name),sha=b=>createHash('sha256').update(b).digest('hex');
function ownedDirectory(path,protect=false){
 if(existsSync(path)){const st=lstatSync(path);if(!st.isDirectory()||st.isSymbolicLink())throw Error('Fixture directory must be regular');}
 else mkdirSync(path,{mode:0o700});
 if(protect)chmodSync(path,0o700);
}
for(const path of [join(project,'.local'),join(project,'.local/phase4-isolation')])ownedDirectory(path);
ownedDirectory(root,true);
if(realpathSync(root)!==root)throw Error('Fixture ancestors must not be aliases');
for(const part of ['home','tmp','clang-cache'])ownedDirectory(join(root,part),true);
const env={PATH:'/usr/bin:/bin',HOME:join(root,'home'),TMPDIR:join(root,'tmp'),LANG:'C',LC_ALL:'C',DEVELOPER_DIR:'/Library/Developer/CommandLineTools',CLANG_MODULE_CACHE_PATH:join(root,'clang-cache'),OPENSSL_CONF:join(root,'openssl.cnf')};
const run=(file,args)=>{const r=spawnSync(file,args,{env,cwd:root,encoding:'utf8',timeout:20000,maxBuffer:32768});return {exitCode:r.status,signal:r.signal,spawnError:r.error?.code??null,stdout:r.stdout??'',stderr:r.stderr??''};};
const bin=join(root,'probe'),cert=join(root,'fixture.der'),source=join(project,'test/phase4/native/isolated-tls-probe.c');
const save=(name,value)=>writeFileSync(join(root,name),JSON.stringify(value,null,2)+'\n',{mode:0o600,flag:'wx'});
if(mode==='prepare'){
 if(existsSync(join(root,'prepared.json'))||existsSync(bin)||existsSync(cert))throw Error('Use a fresh run; preserve existing fixtures');
 writeFileSync(env.OPENSSL_CONF,'[req]\ndistinguished_name=dn\nx509_extensions=ext\nprompt=no\n[dn]\nCN=fixture.vesivo.invalid\n[ext]\nbasicConstraints=critical,CA:false\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:fixture.vesivo.invalid\n',{mode:0o600,flag:'wx'});
 const key=join(root,'fixture.key');
 const generated=run('/usr/bin/openssl',['req','-new','-newkey','rsa:2048','-x509','-nodes','-days','1','-config',env.OPENSSL_CONF,'-keyout',key,'-outform','DER','-out',cert]);
 if(generated.exitCode!==0)throw Error('Synthetic certificate creation failed');
 chmodSync(key,0o600);chmodSync(cert,0o600);
 const compiled=run('/Library/Developer/CommandLineTools/usr/bin/clang',['-isysroot','/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk','-mmacosx-version-min=15.0','-Wno-deprecated-declarations',source,'-framework','Security','-framework','CoreFoundation','-o',bin]);
 save('prepared.json',{compiled,sourceSha256:sha(readFileSync(source)),binarySha256:compiled.exitCode===0?sha(readFileSync(bin)):null,certificateSha256:sha(readFileSync(cert)),keyMaterialSynthetic:true,networkCalls:0});
 if(compiled.exitCode!==0)throw Error('Synthetic probe compilation failed');
 console.log(JSON.stringify({prepared:true,sdkCalls:0,credentialCalls:0,networkCalls:0}));
}else{
 if(existsSync(join(root,'run-01.json')))throw Error('Preserve the first run');
 const preparation=JSON.parse(readFileSync(join(root,'prepared.json')));
 for(const path of [bin,cert,source]){const st=lstatSync(path);if(!st.isFile()||st.isSymbolicLink()||st.nlink!==1)throw Error('Fixture files must not be aliases');}
 if(preparation.compiled?.exitCode!==0||preparation.sourceSha256!==sha(readFileSync(source))||preparation.binarySha256!==sha(readFileSync(bin))||preparation.certificateSha256!==sha(readFileSync(cert)))throw Error('Prepared source, binary or certificate differs');
 const common=`(version 1)\n(allow default)\n(deny mach-lookup (require-not (require-any MACH_NAMES)))\n(deny iokit-open)\n(deny process-fork)\n(deny process-exec (require-not (literal ${JSON.stringify(bin)})))\n(deny network*)\n(deny file-write* (require-not (subpath ${JSON.stringify(root)})))\n(deny file-read* (require-all (subpath "/Users") (require-not (subpath ${JSON.stringify(root)}))))\n`;
 const blockedProfile=common.replace('(require-not (require-any MACH_NAMES))','');
 const tlsProfile=common.replace('MACH_NAMES','(global-name "com.apple.trustd") (global-name "com.apple.trustd.agent")');
 writeFileSync(join(root,'deny-all.sb'),blockedProfile,{mode:0o600,flag:'wx'});writeFileSync(join(root,'tls-only.sb'),tlsProfile,{mode:0o600,flag:'wx'});
 const blocked=run('/usr/bin/sandbox-exec',['-p',blockedProfile,bin,cert]),tlsOnly=run('/usr/bin/sandbox-exec',['-p',tlsProfile,bin,cert]);
 const result={schemaVersion:1,syntheticOnly:true,sdkCalls:0,credentialCalls:0,networkCalls:0,sourceSha256:sha(readFileSync(source)),binarySha256:sha(readFileSync(bin)),certificateSha256:sha(readFileSync(cert)),profiles:{blocked:sha(blockedProfile),tlsOnly:sha(tlsProfile)},blocked,tlsOnly};
 save('run-01.json',result);
 const parse=r=>r.exitCode===0?JSON.parse(r.stdout):null,b=parse(blocked),t=parse(tlsOnly);
 const ok=b?.matchingHostnameAccepted===false&&t?.matchingHostnameAccepted===true&&t?.wrongHostnameRejected===true;
 console.log(JSON.stringify({ok,syntheticOnly:true,sdkCalls:0,credentialCalls:0,networkCalls:0,receipt:'.local/phase4-isolation/'+name+'/run-01.json'}));if(!ok)process.exitCode=1;
}
