import type { MessageView } from '../shared/ipc';

const placeholders: Record<string,string> = {
  interactive: '消息卡片 · 本机暂无正文', post: '富文本消息 · 本机暂无正文',
  image: '[图片]', file: '[文件]', media: '[视频]', audio: '[语音]', sticker: '[表情包]',
  merge_forward: '[合并转发]', system: '[系统消息]', share_calendar_event: '[日程]', video_chat: '[音视频通话]',
};

export function messageBody(m: MessageView) {
  if (m.bodyDeleted) return '正文已删除';
  if (m.deleted) return '消息已撤回';
  return m.text || m.richText || (Object.hasOwn(placeholders,m.msgType) ? placeholders[m.msgType] : '[暂不支持的消息类型]');
}

// Interpret only matched style pairs. Everything else travels to Vue as
// text, including unrecognised tags and incomplete markup in short previews.
export function messageRuns(source: string) {
  const text = source.replace(/<br\s*\/?>/gi, '\n');
  const tokens = [...text.matchAll(/<\/?(?:b|strong|i|u|s)>|(?<!\\)\*\*|(?<!\\)__/gi)];
  const stack: number[] = [], paired = new Map<number,number>();
  for (const [i, token] of tokens.entries()) {
    const marker = token[0].toLowerCase();
    const pos = token.index!;
    if (marker === '__' && /[a-z0-9]/i.test(text[pos-1] ?? '') && /[a-z0-9]/i.test(text[pos+2] ?? '')) continue;
    const top = stack.at(-1);
    if (top !== undefined && (!marker.startsWith('<') || marker.startsWith('</'))
        && tokens[top][0].toLowerCase() === marker.replace('</','<')) {
      paired.set(stack.pop()!,1);
      paired.set(i,-1);
    } else if (!marker.startsWith('</')) stack.push(i);
  }
  const runs: {text:string;bold:boolean;italic:boolean;underline:boolean;strike:boolean;mention:boolean}[] = [];
  const depth = {bold:0,italic:0,underline:0,strike:0};
  let start = 0;
  const push = (end: number) => {
    if (end <= start) return;
    const parts = text.slice(start,end).split(/((?<![\w.@])@(?:群成员 \d+|[\p{L}\p{N}·_-]+))/u);
    for (const [i,part] of parts.entries()) {
      if (part) runs.push({text:part,bold:depth.bold>0,italic:depth.italic>0,
        underline:depth.underline>0,strike:depth.strike>0,mention:i%2===1});
    }
  };
  for (const [i, token] of tokens.entries()) {
    const change = paired.get(i);
    if (!change) continue;
    push(token.index!);
    const marker = token[0].toLowerCase(), tag = marker.replace('</','<');
    const style = tag === '<i>' ? 'italic' : tag === '<u>' ? 'underline' : tag === '<s>' ? 'strike' : 'bold';
    depth[style] += change;
    start = token.index! + marker.length;
  }
  push(text.length);
  return runs;
}
