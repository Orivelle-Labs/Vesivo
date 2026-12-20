import type { ModelConfig } from '../shared/ipc';

export type ModelMode = 'api' | 'chatgpt';
/** Watch scalar content, so a fresh snapshot object cannot reset an unchanged local draft. */
export const modelDraftIdentity = (config: ModelConfig | null | undefined) => JSON.stringify([config?.protocol ?? null, config?.model ?? null, config?.models ?? null]);
export const apiModelDraftIdentity = (config: ModelConfig | null | undefined) => config && config.protocol !== 'codex-app-server' ? JSON.stringify([config.protocol, config.endpoint, config.model]) : null;
export const modelMode = (config: ModelConfig | null | undefined): ModelMode => config?.protocol === 'chatgpt' || config?.protocol === 'codex-app-server' ? 'chatgpt' : 'api';
export function apiAddress(value: string) {
  try {
    const u = new URL(value.trim());
    if (u.username || u.password || u.search || u.hash || !(u.protocol === 'https:' || (u.protocol === 'http:' && ['localhost','127.0.0.1','[::1]'].includes(u.hostname)))) return '';
    const path = u.pathname.replace(/\/+$/, '').replace(/\/(models|responses|chat\/completions)$/, '');
    return u.origin + (path || (u.pathname === '/' ? '/v1' : ''));
  } catch { return ''; }
}
export interface ModelOption { id: string; name: string }
// Many compatible APIs only return an id. Format familiar model slugs for
// display, without exposing provider paths, deployment identifiers or keys.
export function modelName(id: string, name?: string) {
  if (!id) return '';
  if (typeof name === 'string' && name.trim() && name.trim() !== id) return name.trim();
  const slug = id.split('/').pop()!.split(/[:@]/)[0];
  if (/^(?:ep[-_]|deploy(?:ment)?[-_]|ft[-_:]|[a-f0-9-]{16,}$)|[a-z0-9]{18,}/i.test(slug)) return '未命名模型';
  const label = slug.replace(/[_-]+/g,' ').trim().replace(/\b[a-z]/g,c=>c.toUpperCase())
    .replace(/^Gpt (?=\d)/i,'GPT-').replace(/^Deepseek\b/i,'DeepSeek').replace(/^Openai\b/i,'OpenAI');
  return label && label !== id ? label : '未命名模型';
}
export function savedModelName(config:ModelConfig | null | undefined, id = config?.model ?? '') {
  return modelName(id, config?.displayNames?.[id]);
}
export function decodeCatalog(value: unknown, plan: boolean) {
  const v = value as { models?: ModelOption[]; catalogId?: string; manual?: boolean };
  if (!v || typeof v !== 'object' || Object.keys(v).some(k=>!['models','manual','catalogId'].includes(k)) || !Array.isArray(v.models) || v.models.length > 4096 || !v.models.every(m => typeof m?.id === 'string' && Object.keys(m).sort().join('|') === 'id|name' && /^[a-zA-Z0-9_.:/+@-]{1,256}$/.test(m.id)
    && typeof m.name === 'string' && m.name.length > 0 && m.name.length <= 256)) return null;
  if (plan && (!v.catalogId || typeof v.catalogId !== 'string' || !v.models.length || v.manual)) return null;
  if (typeof v.manual !== 'boolean' || v.manual !== (v.models.length === 0) || (!plan && v.catalogId !== undefined)) return null;
  return { models: v.models, catalogId: v.catalogId ?? '', manual: v.manual === true && !v.models.length };
}
export const modelReady = (config: ModelConfig | null | undefined) => config?.ready === true
  && ['openai-chat-completions','openai-responses','chatgpt'].includes(config.protocol);
export const modelProviderLabel = (config: ModelConfig | null | undefined) => !config ? '尚未配置' : config.protocol === 'chatgpt' ? 'ChatGPT' : config.protocol === 'openai-responses' ? 'API · Responses' : config.protocol === 'openai-chat-completions' ? 'API' : '旧接入';
export const modelDisplayLabel = (config: ModelConfig | null | undefined) => config ? `${modelProviderLabel(config)} · ${[...new Set([config.model, ...Object.values(config.models ?? {})])].map(id=>savedModelName(config,id)).join(" / ")}` : '尚未配置模型';
export function modelStatusLabel(config: ModelConfig | null | undefined) {
  if (!config) return '尚未配置';
  if (config.protocol === 'codex-app-server') return '需为 Vesivo 独立登录';
  if (config.protocol === 'codex-cli') return '请重新保存';
  return config.ready ? (config.protocol === 'chatgpt' ? 'ChatGPT 已配置' : 'API 已配置') : '配置尚未就绪';
}
/** Local drafts own their request generation; switching model connections or unmounting rejects late results. */
export function createModelDraftGuard() {
  let generation = 0, closed = false;
  return {
    begin() { return ++generation; },
    invalidate() { generation++; },
    accepts(request: number) { return !closed && request === generation; },
    close() { closed = true; generation++; },
  };
}
