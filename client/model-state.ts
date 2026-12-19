import type { CodexInspection, CodexInstructionSource, ModelConfig } from '../shared/ipc';

export type ModelMode = 'api' | 'codex';
/** Watch scalar content, so a fresh snapshot object cannot reset an unchanged local draft. */
export const modelDraftIdentity = (config: ModelConfig | null | undefined) => JSON.stringify([config?.protocol ?? null, config?.model ?? null,
  config?.protocol === 'codex-app-server' ? [config.profile ?? null, config.instructionSources] : null]);
export const apiModelDraftIdentity = (config: ModelConfig | null | undefined) => config?.protocol === 'openai-chat-completions' ? JSON.stringify([config.endpoint, config.model]) : null;
export const modelMode = (config: ModelConfig | null | undefined): ModelMode => config?.protocol === 'codex-app-server' ? 'codex' : 'api';
export function hasVesivoCodexRules(sources: unknown): sources is CodexInstructionSource[] {
  if (!Array.isArray(sources) || sources.length !== 1) return false;
  const source = sources[0];
  return !!source && typeof source === 'object' && !Array.isArray(source) && Object.keys(source).sort().join('|') === 'path|sha256'
    && source.path === 'builtin:vesivo-codex-instructions:v1' && typeof source.sha256 === 'string' && /^[a-f0-9]{64}$/.test(source.sha256);
}
export function hasReadonlyCodexAuthentication(source: unknown): boolean {
  if (!source || typeof source !== 'object' || Array.isArray(source)) return false;
  const value = source as Record<string, unknown>;
  return Object.keys(value).sort().join('|') === 'kind|readOnly'
    && value.kind === 'local-codex-auth' && value.readOnly === true;
}
export const modelReady = (config: ModelConfig | null | undefined) => config?.ready === true
  && (config.protocol !== 'codex-app-server' || config.profile === 'vesivo-isolated-local-auth-v1' && hasReadonlyCodexAuthentication(config.authenticationSource) && hasVesivoCodexRules(config.instructionSources));
export const modelProviderLabel = (config: ModelConfig | null | undefined) => config?.protocol === 'codex-app-server' ? '本机 Codex' : config ? 'API' : '尚未配置';
export const modelDisplayLabel = (config: ModelConfig | null | undefined) => config ? `${modelProviderLabel(config)} · ${config.model}` : '尚未配置模型';
export function modelStatusLabel(config: ModelConfig | null | undefined) {
  if (!config) return '尚未配置';
  if (config.protocol === 'codex-app-server' && (config.profile !== 'vesivo-isolated-local-auth-v1' || !hasReadonlyCodexAuthentication(config.authenticationSource))) return '需核对本机鉴权';
  if (config.protocol === 'codex-app-server' && !hasVesivoCodexRules(config.instructionSources)) return '需重新核对独立规则';
  if (config.ready) return config.protocol === 'codex-app-server' ? '本机鉴权与独立规则已核对' : 'API 已配置';
  return config.protocol === 'codex-app-server' ? '已保存，需重新核对' : '配置尚未就绪';
}
export function codexInspectionLabel(inspection: CodexInspection | null, now: number) {
  if (!inspection) return '尚未核对本机鉴权、模型与独立规则';
  if (inspection.profile !== 'vesivo-isolated-local-auth-v1' || !hasReadonlyCodexAuthentication(inspection.authenticationSource)) return '请重新核对本机鉴权、模型与独立规则';
  if (inspection.authState === 'api_key') return '当前为 API Key 登录，不能作为订阅接入';
  if (inspection.authState === 'signed_out') return '本机 ChatGPT 鉴权尚未就绪';
  if (!inspection.compatible) return '此安装尚不满足接入要求';
  if (!hasVesivoCodexRules(inspection.instructionSources)) return '未核对 Vesivo 独立规则，请重新核对';
  if (!inspection.inspectionId || inspection.expiresAtMs <= now) return '核对结果已过期，请重新核对';
  if (!inspection.models.length) return '未取得当前可用的模型列表';
  return 'Vesivo 本机鉴权与独立规则已核对，尚未进行推理测试';
}
export function canSaveCodex(inspection: CodexInspection | null, installationId: string, model: string, now: number, acceptVesivoRules = false) {
  return acceptVesivoRules && !!inspection && inspection.profile === 'vesivo-isolated-local-auth-v1' && hasReadonlyCodexAuthentication(inspection.authenticationSource) && hasVesivoCodexRules(inspection.instructionSources) && inspection.installationId === installationId && inspection.authState === 'chatgpt'
    && inspection.compatible && !!inspection.inspectionId && inspection.expiresAtMs > now
    && inspection.models.some(item => item.id === model);
}
export function modelBudgetDescription(protocol?: ModelConfig['protocol']) {
  if (protocol === 'codex-app-server') return '本机 Codex 的 token 设定值是按真实报告用量停止下一轮的阈值，单轮可能超过。每轮开始冻结剩余额度；用量缺失时保留冻结并等待你决定，冻结值不代表实际 token 或费用。模型回合不等于上游网络请求次数。';
  if (protocol === 'openai-chat-completions') return 'API 模式按服务实际报告的 usage 累计 token，并在调用前预留预算。缺失用量会保留预留，不估算费用。';
  return 'token 的具体预算口径取决于所选模型接入。配置模型后，可在这里查看对应的预留或停止阈值说明。';
}
/** Local drafts own their request generation; switching mode/installation or unmounting rejects late results. */
export function createModelDraftGuard() {
  let generation = 0, closed = false;
  return {
    begin() { return ++generation; },
    invalidate() { generation++; },
    accepts(request: number) { return !closed && request === generation; },
    close() { closed = true; generation++; },
  };
}
