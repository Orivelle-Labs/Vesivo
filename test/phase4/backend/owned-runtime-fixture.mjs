/** Synthetic test inputs only. A marker in a fixture is not OS-policy evidence. */
import { mkdirSync } from 'node:fs';
import { resolve,join } from 'node:path';
import { externalRuntimePaths } from '../../../src/cli/adapter.js';
export function syntheticRuntimeEnvironment(dataDir,{prepare=true}={}) {
  const node=externalRuntimePaths(dataDir,'node');
  if(prepare)for(const kind of ['node','feishu'])for(const path of Object.values(externalRuntimePaths(dataDir,kind)))mkdirSync(path,{recursive:true,mode:0o700});
  return {VESIVO_EXTERNAL_PROFILE:'owned-seatbelt-v1',VESIVO_DATA_DIR:resolve(dataDir),HOME:node.home,TMPDIR:node.tmp,TMP:node.tmp,TEMP:node.tmp,XDG_CONFIG_HOME:node.config,XDG_CACHE_HOME:node.cache,XDG_DATA_HOME:node.data,XDG_STATE_HOME:node.state,OPENSSL_CONF:join(node.config,'openssl.cnf'),OPENSSL_CONF_INCLUDE:node.config,OPENSSL_MODULES:join(node.config,'openssl-modules'),OPENSSL_ENGINES:join(node.config,'openssl-engines')};
}
