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

// Approval and inbox excerpts use 420 (+ ellipsis) and 600 UTF-16 units,
// stopping one unit early if a supplementary character would be split.
// Chat, topic and focus excerpts use 90, 128 (+ ellipsis) and 2400 scalars.
function mayBeClipped(text: string) {
  const n = text.length;
  if (n === 599 || n === 600 || ((n === 420 || n === 421) && text.endsWith('…'))) return true;
  if (n >= 90 && n <= 257) {
    const count = Array.from(text).length;
    return count === 90 || (count === 129 && text.endsWith('…'));
  }
  return n >= 2400 && n <= 4800 && Array.from(text).length === 2400;
}

function lineBreaks(text: string, inParagraph: boolean) {
  if (/`|<(?:code|pre)\b/i.test(text)) return text;
  let result = '', start = 0;
  for (const tag of text.matchAll(/(?<!\\)<br[ \t]*(?:\/[ \t]*)?>/gi)) {
    const next = tag.index + tag[0].length;
    const before = text[tag.index-1] ?? '', after = text[next] ?? '';
    // Outside a paragraph, a standalone <br> may be a discussion of HTML.
    if (!inParagraph && (!before || !after || /[ \t]/.test(before + after))) continue;
    result += text.slice(start,tag.index);
    if (!/[\r\n]/.test(before + after) && !result.endsWith('\n\n')) result += '\n';
    start = next;
  }
  return result + text.slice(start);
}

// Older snapshots may still contain Feishu's paragraph wrappers. Only unwrap
// a sequence covering the whole message. Never parse arbitrary HTML or decode
// entities: all remaining text, including links, stays in Vue text nodes.
export function messageParagraphs(source: string, preview = false) {
  if (!source.includes('<')) return source;
  const tags = source.matchAll(/<(\/?)p[ \t]*>/gi);
  const clipped = preview && mayBeClipped(source);
  const paragraphs: string[] = [];
  let end = 0, blank = false;
  for (const open of tags) {
    const close = tags.next().value;
    const gap = source.slice(end,open.index);
    if (open[1] || gap.trim() || (close ? !close[1] : !clipped)) return source;
    let body = source.slice(open.index + open[0].length,close?.index);
    // A list excerpt can end halfway through its closing tag.
    if (!close) body = body.replace(/<(?:\/p?|br?[ \t]*\/?)?(?=…?$)/i,'');
    const line = lineBreaks(body,true).trim();
    if (line) {
      if (paragraphs.length && (blank || /\n\s*\n/.test(gap))) paragraphs.push('');
      paragraphs.push(line);
    }
    blank = !line;
    end = close ? close.index + close[0].length : source.length;
  }
  if (!end) return lineBreaks(source,false);
  const tail = source.slice(end).trim();
  if (!paragraphs.length || (tail && !(clipped && /^(?:<p?)?…?$/i.test(tail)))) return source;
  return paragraphs.join('\n') + (tail.endsWith('…') ? '…' : '');
}

// Match only the inline styles that Feishu emits. Keep the original token
// offsets so unrecognised or unpaired markup remains plain text in Vue.
export function messageRuns(source: string, preview = false, singleLine = false) {
  let text = messageParagraphs(source,preview);
  if (singleLine) text = text.replace(/\s+/g,' ').trim();
  const tokens = [...text.matchAll(/`[^`]*`|(?:\\?<|&lt;)(\\?\/)?(b|strong|i|u|s)[ \t]*(?:\\?>|&gt;)|(?<!\\)\*\*|(?<!\\)__/gi)];
  const open = new Map<string,number[]>(), paired = new Map<number,number>();
  for (const [i, token] of tokens.entries()) {
    if (token[0].startsWith('`')) continue; // Keep example code literal.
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
export function plainMessageText(source: string, preview = false, singleLine = false) {
  return messageRuns(source,preview,singleLine).map(run=>run.text).join('');
}
