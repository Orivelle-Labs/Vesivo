import type { MessageContent } from '../shared/ipc';

const placeholders: Record<string,string> = {
  interactive: '消息卡片 · 本机暂无正文', post: '富文本消息 · 本机暂无正文',
  image: '[图片]', file: '[文件]', media: '[视频]', audio: '[语音]', sticker: '[表情包]',
  merge_forward: '[合并转发]', system: '[系统消息]', share_calendar_event: '[日程]', video_chat: '[音视频通话]',
};

export function messageBody(m: MessageContent) {
  if (m.bodyDeleted) return '正文已删除';
  if (m.deleted) return '消息已撤回';
  return m.text || m.richText || (Object.hasOwn(placeholders,m.msgType) ? placeholders[m.msgType] : '[暂不支持的消息类型]');
}

// The native chat list clips at 90 Unicode scalars. Approval and inbox
// excerpts use 420 (+ ellipsis) and 600 UTF-16 units, stopping one unit
// early if a supplementary character would be split. Focus excerpts are longer.
function mayBeClipped(text: string) {
  return text.length >= 599 || ((text.length === 420 || text.length === 421) && text.endsWith('…'))
    || (text.length >= 90 && text.length <= 180 && Array.from(text).length === 90);
}

// Match only the inline styles that Feishu emits. Keep the original token
// offsets so unrecognised or unpaired markup remains plain text in Vue.
export function messageRuns(source: string, preview = false) {
  let text = source.replace(/<br\s*\/?>/gi, '\n');
  const tokens = [...text.matchAll(/(?:\\?<|&lt;)(\\?\/)?(b|strong|i|u|s)[ \t]*(?:\\?>|&gt;)|(?<!\\)\*\*|(?<!\\)__/gi)];
  const open = new Map<string,number[]>(), paired = new Map<number,number>();
  for (const [i, token] of tokens.entries()) {
    const marker = (token[2] ?? token[0]).toLowerCase();
    const pos = token.index!;
    if (marker === '__' && /[a-z0-9]/i.test(text[pos-1] ?? '') && /[a-z0-9]/i.test(text[pos+2] ?? '')) continue;
    // A stray Markdown marker inside a rich-text block must not hide </b>.
    const stack = open.get(marker) ?? [];
    if (token[1] || (!token[2] && stack.length)) {
      const start = stack.pop();
      if (start === undefined) continue;
      paired.set(start,1);
      paired.set(i,-1);
    } else {
      stack.push(i);
      open.set(marker,stack);
    }
  }
  // Chat, task and approval excerpts can be cut in the middle of a bold
  // span or its closing tag. Never repair an incomplete tag in a full body.
  if (preview && (open.get('b')?.length || open.get('strong')?.length) && mayBeClipped(source)) {
    for (const tag of ['b','strong']) {
      const pending = open.get(tag);
      if (!pending?.length) continue;
      for (const i of pending) paired.set(i,1);
      const tail = text.match(/<\/[a-z]*(?=…?$)/i)?.[0];
      if (tail && ('</'+tag+'>').startsWith(tail.toLowerCase())) {
        text = text.slice(0,text.lastIndexOf('<')) + (text.endsWith('…') ? '…' : '');
      }
    }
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
    const tag = token[2]?.toLowerCase();
    const style = tag === 'i' ? 'italic' : tag === 'u' ? 'underline' : tag === 's' ? 'strike' : 'bold';
    depth[style] += change;
    start = token.index! + token[0].length;
  }
  push(text.length);
  return runs;
}

// Native options and text inputs cannot contain styled spans.
export function plainMessageText(source: string, preview = false) {
  return messageRuns(source,preview).map(run=>run.text).join('');
}
