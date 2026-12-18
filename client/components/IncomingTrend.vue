<script setup lang="ts">
import { computed, ref } from 'vue';
import { useClientStore } from '../stores/client';
import { trafficSeries } from '../overview';

const client = useClientStore();
const week = ref(false);
const hour = computed(() => new Date(client.now).setMinutes(0,0,0));
const chart = computed(() => trafficSeries(client.snapshot?.data.traffic,week.value,hour.value));
const focus = ref<number>();
</script>
<template>
  <section class="card trend">
    <div class="hd">
      <h2>收信趋势</h2>
      <div class="segment" role="group" aria-label="统计范围">
        <button :aria-pressed="!week" @click="week=false; focus=undefined">今天</button>
        <button :aria-pressed="week" @click="week=true; focus=undefined">近 7 天</button>
      </div>
    </div>
    <div class="totals">
      <div><strong>{{chart.p2p+chart.group}}</strong><span>条消息</span></div>
      <div><strong>{{chart.active}}</strong><span>个活跃会话</span></div>
    </div>
    <div class="plot">
      <div class="axis" aria-hidden="true">
        <div v-for="i in [0,1,2,3]" :key="i" :style="{bottom:i*100/3+'%'}"><span>{{i*chart.tick}}</span></div>
      </div>
      <div class="bars">
        <div v-for="(b,i) in chart.bins" :key="b.label" class="bin" tabindex="0" role="img"
          :aria-label="b.range+'，私聊 '+b.p2p+' 条，群聊 '+b.group+' 条，其中 '+b.mentions+' 条 @我'"
          @mouseenter="focus=i" @mouseleave="focus=undefined" @focus="focus=i" @blur="focus=undefined">
          <span class="bar" :style="{height:(b.p2p+b.group)*100/(3*chart.tick)+'%'}">
            <i class="group" :style="{flex:b.group}"/><i class="direct" :style="{flex:b.p2p}"/>
          </span>
          <em>{{b.label}}</em>
          <span v-if="focus===i" class="tip" :class="{first:i<2,last:i>=chart.bins.length-2}">
            {{ b.range }}　{{ b.p2p+b.group }} 条<br>私聊 {{ b.p2p }}　群聊 {{ b.group }}
          </span>
        </div>
      </div>
      <span v-if="!chart.p2p && !chart.group" class="no-traffic">暂无收信记录</span>
    </div>
    <div class="key">
      <span><i class="direct"/>私聊 <b>{{chart.p2p}}</b></span>
      <span><i class="group"/>群聊 <b>{{chart.group}}</b></span>
      <span class="mentions">其中 {{chart.mentions}} 条 @我</span>
    </div>
  </section>
</template>
