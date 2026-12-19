import type { AgentMemory } from '../shared/agent';

export const groups = [
  {kind:'knowledge',label:'知识',icon:'openbook'}, {kind:'experience',label:'经验',icon:'light'},
  {kind:'habit',label:'习惯',icon:'repeat'}, {kind:'style',label:'交流风格',icon:'messages'},
] as const;
export const memoryOptions = groups.map(({kind:value,label}) => ({value,label}));
export const category=(m:AgentMemory)=>m.category??(m.kind==='owner_preference'?m.source.type==='reply_review'?'experience':'habit':'knowledge');
