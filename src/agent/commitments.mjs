// Local, conservative rules. Only an owner's actual turn can create work.
// Day-level deadlines retain their precision. Do not invent a delivery hour.
const datePattern = /今天|明天|后天|(?:下|这|本)?(?:周|星期)[日天一二三四五六]/u;
function dueDay(body,atMs){
 const label=body.match(datePattern)?.[0];
 if(!label)return null;
 const day=new Date(atMs),offset=['今天','明天','后天'].indexOf(label);
 if(offset>=0)day.setDate(day.getDate()+offset);
 else {
  const target='一二三四五六日'.indexOf(label.at(-1).replace('天','日'));
  let delta=target-(day.getDay()+6)%7;
  if(label.startsWith('下'))delta+=7;
  else if(delta<0)return null;
  day.setDate(day.getDate()+delta);
 }
 return [day.getFullYear(),day.getMonth()+1,day.getDate()].map(n=>String(n).padStart(2,'0')).join('-');
}
const action=/(整理|更新|发给|发你|提交|交付|验收|确认|跟进|修复|提供|发出|回复|反馈|处理|完成|核对|复核|同步|安排|给你|给大家|补齐|输出|对接|排查|推进|落实|发送|发一下|发)/u;
export function commitment(body,atMs){
 if(!body||body.length>260||/[?？“”「」<>]|不(会|能|要|用|确定|行|做|了)|没法|无法|如果|可能|争取|可以吗|要不|已经|再说|看情况|建议|希望|能否|假如|取消|暂缓|尽量|^(?:转发|引用)/u.test(body))return null;
 const line=body.replace(/^(.{2,18}?)我(来|会|负责|将)([\u4e00-\u9fff]{2,4})[。！]?$/u,(s,object,owner,act)=>
  /[，,。；;！!]/.test(object)?s:'我'+owner+act+object).split(/[，,。；;！!\n]/u).map(x=>x.trim()).find(x=>/^(?:我(?:来|会|负责|这边|将|打算)?|由我|交给我|我们定了|说定了我)/u.test(x)&&action.test(x));
 if(!line||/了$|过了|完成了|发过|昨天|想让|需要你|请你|等你|你来|他来|她来|看看|确认下再说/u.test(line))return null;
 const verb=line.match(action)?.[0];
 const topic=line.replace(datePattern,'').replace(/^(?:我(?:来|会|负责|这边|将|打算)?|由我|交给我|我们定了|说定了我)/u,'')
  .replace(/^(?:上午|下午|晚上|早上|前|之前|内|先|会|再|来|把|将|负责)+/u,'').replace(verb,'').replace(/(?:一下|下|给大家|给你|给你们|给他|给她|给我|一份|给|吧|的)$/u,'').trim();
 if(!topic&&!datePattern.test(body)&&!/(?:我来|负责|由我)/u.test(line))return null;
 if(!topic&&/^(?:发|给你|确认|处理|核对)$/u.test(verb))return null;
 const title=(topic?(/^(?:发你|给你|给大家|发给)$/.test(verb)?'发送':verb)+topic:line).slice(0,58);
 return {title,topic:topic.slice(0,48),verb,dueDay:dueDay(line,atMs)};
}
export function matchWork(items,m,plan){
 const exact=items.filter(t=>m.parentId&&t.source.messageIds.includes(m.parentId));
 if(exact.length===1)return exact[0];
 const related=items.filter(t=>t.topic?.length>=2&&m.text.includes(t.topic)&&(!plan||plan.topic===t.topic&&plan.verb===t.verb));
 if(related.length===1)return related[0];
 if(plan)return items.find(t=>t.title===plan.title);
}
