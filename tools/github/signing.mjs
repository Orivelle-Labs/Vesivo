// Capture the two inputs before launching git, npm, cargo or any other subprocess.
import { createHash, X509Certificate } from 'node:crypto';
import { spawnSync } from 'node:child_process';

export function githubIdentity(env, command) {
  const encoded = env.CODESIGN_CERTIFICATE_P12_BASE64;
  const password = env.CODESIGN_CERTIFICATE_PASSWORD;
  delete env.CODESIGN_CERTIFICATE_P12_BASE64;
  delete env.CODESIGN_CERTIFICATE_PASSWORD;
  if (!encoded && !password) return null;
  const manual = env.GITHUB_EVENT_NAME === 'workflow_dispatch' && env.GITHUB_REF === 'refs/heads/main';
  const tag = env.GITHUB_EVENT_NAME === 'push' && /^refs\/tags\/v\d+\.\d+\.\d+$/.test(env.GITHUB_REF);
  if (env.GITHUB_ACTIONS !== 'true' || env.RUNNER_ENVIRONMENT !== 'github-hosted' ||
      env.GITHUB_REPOSITORY !== 'Orivelle-Labs/Vesivo' || !(manual || tag) ||
      command !== 'candidate' || !encoded || !password || /[\r\n\0]/.test(password))
    throw Error('Expected an authorized macOS signing job');
  const p12 = Buffer.from(encoded,'base64');
  if (p12.length > 262144 || p12.toString('base64') !== encoded) throw Error('Invalid P12 encoding');
  return {p12, password};
}

export function validateGithubIdentity(identity, pin) {
  const result = spawnSync('/usr/bin/openssl',
    ['pkcs12','-nokeys','-passin','env:VESIVO_IMPORT_PASSWORD'],
    {input:identity.p12,env:{VESIVO_IMPORT_PASSWORD:identity.password},timeout:15000,encoding:'utf8'});
  if (result.status !== 0) throw Error('Cannot open the signing certificate');
  const cert = new X509Certificate(result.stdout.slice(result.stdout.indexOf('-----BEGIN CERTIFICATE-----')));
  const digest = algorithm => createHash(algorithm).update(cert.raw).digest('hex');
  if (cert.subject !== 'CN='+pin.subject || cert.issuer!==cert.subject || !cert.verify(cert.publicKey) ||
      cert.ca || !cert.keyUsage?.includes('1.3.6.1.5.5.7.3.3') ||
      Date.parse(cert.validFrom)>Date.now() || Date.parse(cert.validTo)<=Date.now() ||
      digest('sha256')!==pin.certificateSha256 || digest('sha1')!==pin.certificateSha1)
    throw Error('GitHub signing certificate differs from the Vesivo public pin');
}
