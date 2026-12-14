import { createInterface } from 'node:readline';
import { ClientService } from './service.mjs';
import { INTERNAL } from './schema.mjs';
import { NativeCredentials } from './native-credentials.mjs';
import { NativeModel } from './native-model.mjs';
const output=value=>process.stdout.write(JSON.stringify(value)+'\n');
const credentials=new NativeCredentials(output);
const model=new NativeModel(output);
let service;
try {service=new ClientService({dataDir:process.env.VESIVO_DATA_DIR,cliPath:process.env.VESIVO_CLI_PATH,credentialStore:credentials,modelClient:model,onState:snapshot=>output({event:'state',snapshot})});}
catch {process.stderr.write('vesivo_worker:storage_failure\n');process.exit(1);}
const input=createInterface({input:process.stdin,crlfDelay:Infinity});
let stopping=false;
input.on('line',line=>{
 if(line.length>262144){output({requestId:'invalid',ok:false,revision:service.revision,error:{kind:'validation',message:'请求过大。'}});return;}
 let request;try{request=JSON.parse(line);}catch{output({requestId:'invalid',ok:false,revision:service.revision,error:{kind:'protocol',message:'请求格式无效。'}});return;}
 if(request&&Object.keys(request).length===1&&request.nativeCredentialReply){credentials.receive(request.nativeCredentialReply);return;}
 if(request&&Object.keys(request).length===1&&request.nativeModelReply){model.receive(request.nativeModelReply);return;}
 if(line.length>65536){output({requestId:'invalid',ok:false,revision:service.revision,error:{kind:'validation',message:'请求过大。'}});return;}
 service.handle(request,{internal:INTERNAL.has(request?.method)}).then(output).catch(()=>output({requestId:request?.requestId??'invalid',ok:false,revision:service.revision,error:{kind:'process',message:'客户端操作未完成。'}}));
});
async function stop(){if(stopping)return;stopping=true;input.close();credentials.close();model.close();await service.shutdown();process.exit(0);}
input.on('close',stop);process.on('SIGTERM',stop);process.on('SIGINT',stop);
process.on('uncaughtException',()=>{process.stderr.write('vesivo_worker:process_failure\n');stop();});
process.on('unhandledRejection',()=>{process.stderr.write('vesivo_worker:async_failure\n');stop();});
