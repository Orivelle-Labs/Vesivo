<script setup lang="ts">
import { computed } from 'vue';
import type { KnowledgeType, Verification } from '../../shared/agent';
import { knowledgeTypes, verificationFor, verificationLabels, verificationHelp, type KnowledgeDraft } from '../memory';
import ChoiceMenu from './ChoiceMenu.vue';

const props=defineProps<{text:string; disabled?:boolean}>();
const draft=defineModel<KnowledgeDraft>({required:true});
const types=(Object.keys(knowledgeTypes) as KnowledgeType[]).map(value=>({value,label:knowledgeTypes[value]}));
const states=(Object.keys(verificationLabels) as Verification[]).map(value=>({value,label:verificationLabels[value]}));
const state=computed(()=>verificationFor(draft.value,props.text));
function chooseState(verification:Verification) {
  draft.value={...draft.value,choice:{verification,text:props.text.trim()}};
}
function chooseType(knowledgeType:KnowledgeType|'') {
  if (knowledgeType) draft.value={...draft.value,knowledgeType};
}
</script>

<template>
  <div class="knowledge-fields">
    <div>
      <span class="vs-label">知识类型</span>
      <ChoiceMenu :model-value="draft.knowledgeType??draft.original.knowledgeType??''" :options="types"
        placeholder="未分类" label="知识类型" :disabled="disabled" @update:model-value="chooseType"/>
    </div>
    <div>
      <span class="vs-label">验证状态</span>
      <ChoiceMenu :model-value="state" label="验证状态" :options="states" :disabled="disabled" @update:model-value="chooseState"/>
    </div>
    <p aria-live="polite">{{verificationHelp[state]}}</p>
  </div>
</template>
