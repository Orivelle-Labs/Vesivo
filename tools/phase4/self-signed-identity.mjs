/** Create owner Downloads signing materials; project-only mode is for fixtures. Never imports keys or changes trust. */
import { randomBytes, createHash, X509Certificate, createPrivateKey, createPublicKey } from 'node:crypto';
import { constants, existsSync, mkdirSync, readFileSync, writeFileSync, chmodSync, lstatSync, realpathSync, openSync, fstatSync, readSync, closeSync } from 'node:fs';
import { resolve, join, relative, dirname, isAbsolute } from 'node:path';
import { userInfo } from 'node:os';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';

const ROOT=fileURLToPath(new URL('../../',import.meta.url));
const digest=(bytes,algorithm='sha256')=>createHash(algorithm).update(bytes).digest('hex');
const PRIVATE_LIMITS=Object.freeze({'certificate.der':16384,'private-key.pem':65536,password:256,'identity.p12':262144,'p12-password':256});
const privateFile=(stat,limit)=>stat.isFile()&&stat.nlink===1&&stat.uid===process.getuid()&&(stat.mode&0o777)===0o600&&stat.size>0&&stat.size<=limit;
export function privateDownloadMaterialsPath(path,{downloadRoot=join(userInfo().homedir,'Downloads'),mustExist=true}={}) {
  if(!isAbsolute(path))throw Error('Use an absolute owner Downloads signing-material reference');
  const base=resolve(downloadRoot),parent=lstatSync(base);
  if(!parent.isDirectory()||parent.isSymbolicLink()||parent.uid!==process.getuid()||realpathSync(base)!==base)throw Error('Signing materials require the real owner Downloads directory');
  const dest=resolve(path),name=relative(base,dest);
  if(!/^Vesivo-Signing-[A-Za-z0-9-]{1,80}$/.test(name))throw Error('Signing materials must remain in one Vesivo-Signing directory directly under Downloads');
  let stat;try{stat=lstatSync(dest);}catch(error){if(error.code!=='ENOENT')throw error;if(mustExist)throw Error('Owner Downloads signing materials are missing');}
  if(stat&&(!stat.isDirectory()||stat.isSymbolicLink()||stat.uid!==process.getuid()||(stat.mode&0o777)!==0o700))throw Error('Signing materials must be an owner-only real directory');
  return dest;
}
export function validatePrivateIdentityFiles(directory) {
  const dir=lstatSync(directory);
  if(!dir.isDirectory()||dir.isSymbolicLink()||dir.uid!==process.getuid()||(dir.mode&0o777)!==0o700)throw Error('Private signing directory ownership or permissions are unsafe');
  for(const [name,limit]of Object.entries(PRIVATE_LIMITS)){const st=lstatSync(join(directory,name));if(st.isSymbolicLink()||!privateFile(st,limit))throw Error('Private identity file ownership, type, size or permissions are unsafe');}
}
export function readPrivateIdentityFile(directory,name) {
  const limit=PRIVATE_LIMITS[name];if(!limit)throw Error('Unsupported private identity file');
  validatePrivateIdentityFiles(directory);const path=join(directory,name),before=lstatSync(path),fd=openSync(path,constants.O_RDONLY|constants.O_NOFOLLOW);
  try {
    const stat=fstatSync(fd);if(!privateFile(stat,limit)||before.dev!==stat.dev||before.ino!==stat.ino)throw Error('Private signing file changed before reading');
    const bytes=Buffer.alloc(limit+1);let size=0,count;
    while(size<bytes.length&&(count=readSync(fd,bytes,size,bytes.length-size,null))>0)size+=count;
    const after=fstatSync(fd);if(size>limit||size!==stat.size||after.size!==stat.size||after.mtimeMs!==stat.mtimeMs)throw Error('Private signing file changed or exceeded its read bound');
    return bytes.subarray(0,size);
  } finally {closeSync(fd);}
}
export function verifyIdentityFiles(directory) {
  validatePrivateIdentityFiles(directory);
  const bytes=readPrivateIdentityFile(directory,'certificate.der'),cert=new X509Certificate(bytes);
  const key=createPrivateKey({key:readPrivateIdentityFile(directory,'private-key.pem'),passphrase:readPrivateIdentityFile(directory,'password').toString('utf8')});
  const pub=createPublicKey(key).export({format:'der',type:'spki'}),certificatePub=cert.publicKey.export({format:'der',type:'spki'});
  if(cert.issuer!==cert.subject||!cert.verify(cert.publicKey)||cert.ca||!cert.keyUsage?.includes('1.3.6.1.5.5.7.3.3')||!pub.equals(certificatePub)||cert.publicKey.asymmetricKeyType!=='rsa'||cert.publicKey.asymmetricKeyDetails.modulusLength<3072||Date.parse(cert.validFrom)>Date.now()||Date.parse(cert.validTo)<=Date.now())throw Error('Signing certificate, private key, purpose or validity mismatch');
  return {certificateSha256:digest(bytes),certificateSha1:digest(bytes,'sha1')};
}
function run(args) {
  const r=spawnSync('/usr/bin/openssl',args,{encoding:'utf8',maxBuffer:1024*1024,timeout:120000});
  if(r.status!==0)throw Error('Project signing identity creation failed; private files retained for owner inspection');
  return r.stdout;
}
export function createIdentity(out,{root=ROOT,subject='Vesivo Code Signing',storage='project'}={}) {
  root=realpathSync(root);const dest=resolve(root,out),rel=relative(root,dest);
  const validLocation=storage==='download'?privateDownloadMaterialsPath(dest,{downloadRoot:root,mustExist:false})===dest:storage==='project'&&rel.startsWith('.local/')&&!rel.split('/').some(x=>['','..','.'].includes(x));
  if(!validLocation||!/^Vesivo(?: [A-Za-z0-9-]+){1,5}$/.test(subject))throw Error('Use a private signing-material directory and a Vesivo signing subject');
  let parent=root;for(const part of rel.split('/').slice(0,-1)){parent=join(parent,part);if(!existsSync(parent))mkdirSync(parent,{mode:0o700});const st=lstatSync(parent);if(!st.isDirectory()||st.isSymbolicLink())throw Error('Unsafe private signing directory');}
  if(existsSync(dest))throw Error('Signing identity directory already exists; never overwrite an existing key');
  mkdirSync(dest,{mode:0o700});const previous=process.umask(0o077);
  try {
    const passwordFile=join(dest,'password'),p12Password=join(dest,'p12-password'),key=join(dest,'private-key.pem'),certificate=join(dest,'certificate.pem'),der=join(dest,'certificate.der'),p12=join(dest,'identity.p12'),conf=join(dest,'certificate.cnf');
    writeFileSync(passwordFile,randomBytes(32).toString('base64url'),{mode:0o600,flag:'wx'});
    writeFileSync(p12Password,randomBytes(32).toString('base64url'),{mode:0o600,flag:'wx'});
    writeFileSync(conf,`[req]\nprompt=no\ndistinguished_name=subject\nx509_extensions=code_signing\n[subject]\nCN=${subject}\n[code_signing]\nbasicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=codeSigning\nsubjectKeyIdentifier=hash\nauthorityKeyIdentifier=keyid,issuer\n`,{mode:0o600,flag:'wx'});
    run(['genpkey','-algorithm','RSA','-pkeyopt','rsa_keygen_bits:3072','-aes-256-cbc','-pass','file:'+passwordFile,'-out',key]);
    run(['req','-new','-x509','-sha256','-days','3650','-key',key,'-passin','file:'+passwordFile,'-config',conf,'-out',certificate]);
    run(['x509','-in',certificate,'-outform','DER','-out',der]);
    // OpenSSL consumes two lines when input/output password sources are the same
    // file. Separate protected references work on the installed LibreSSL as well.
    run(['pkcs12','-export','-inkey',key,'-passin','file:'+passwordFile,'-in',certificate,'-out',p12,'-passout','file:'+p12Password]);
    // This is a pinned self-signed leaf, not a CA: verify its own signature,
    // signing purpose, validity and matching key without granting CA powers.
    verifyIdentityFiles(dest);
    for(const path of [key,certificate,der,p12,passwordFile,p12Password,conf])chmodSync(path,0o600);
    const bytes=readFileSync(der),validity=run(['x509','-in',certificate,'-noout','-dates']).trim().split('\n');
    const result={schemaVersion:1,kind:'self-signed',subject,certificateSha256:digest(bytes),certificateSha1:digest(bytes,'sha1'),validity,privateDirectory:relative(root,dest),publicCertificate:relative(root,der),privateKeyEncrypted:true,keychainImported:false,trustSettingsChanged:false,notarized:false};
    writeFileSync(join(dest,'identity.json'),JSON.stringify(result,null,2)+'\n',{mode:0o600,flag:'wx'});return result;
  } finally {process.umask(previous);}
}
if(process.argv[1]&&import.meta.url===pathToFileURL(resolve(process.argv[1])).href){try{if(process.argv.length!==4||process.argv[2]!=='--out')throw Error('Usage: self-signed-identity.mjs --out <absolute-Downloads/Vesivo-Signing-new-directory>');const dest=privateDownloadMaterialsPath(process.argv[3],{mustExist:false});console.log(JSON.stringify(createIdentity(dest,{root:dirname(dest),storage:'download'}),null,2));}catch(e){console.error(e.message);process.exitCode=1;}}
