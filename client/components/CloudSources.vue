<script setup lang="ts">
import { computed } from 'vue';
import type { CloudSource } from '../../shared/agent';

const props = defineProps<{ documents?: CloudSource[] }>();
const labels: Record<string, string> = {
  read: '已阅读', partial: '仅读取部分内容', scope: '需补充飞书权限',
  permission: '无权访问', unsupported: '暂不支持', not_found: '文档不存在',
  protocol: '无法核对内容', validation: '链接无效', network: '网络异常',
};
const entries = computed(() => props.documents?.filter(d => !d.sameAs));
const missing = computed(() => entries.value?.filter(d => d.status !== 'read').length ?? 0);
</script>

<template>
  <details v-if="entries?.length" class="cloud-sources">
    <summary>参考云文档 · {{ entries.length }} 份<span v-if="missing"> · {{ missing }} 份未完整读取</span></summary>
    <div v-for="d in entries" :key="d.url" class="cloud-file">
      <strong>{{ d.title || '飞书云文档' }}</strong>
      <span>{{ labels[d.status] || '读取失败' }}<template v-if="d.characters"> · {{ d.characters.toLocaleString() }} 字符</template></span>
      <small v-if="d.note">{{ d.note }}</small>
      <small class="cloud-link">{{ d.url }}</small>
    </div>
  </details>
</template>

<style scoped>
.cloud-sources { min-width: 0; max-height: 9rem; overflow: auto; font-size: 12px; line-height: 1.6; padding: 4px 0; }
summary { cursor: pointer; font-weight: 500; }
.cloud-file { display: grid; grid-template-columns: minmax(0,1fr) auto; gap: 2px 8px; padding: 4px 6px; overflow-wrap: anywhere; }
.cloud-file small { grid-column: 1/-1; font-size: 11px; opacity: .8; }
.cloud-link { user-select: text; }
</style>
