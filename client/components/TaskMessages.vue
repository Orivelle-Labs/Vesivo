<script setup lang="ts">
import type { taskSources } from '../tasks';
import { dayName, localDay, timeName } from '../tasks';
defineProps<{ rows: ReturnType<typeof taskSources>; today:string }>();
</script>
<template>
  <div class="convo">
    <div v-for="row in rows" :key="row.id" class="msg" :class="{mine:row.me}">
      <span aria-hidden="true" class="avatar">{{Array.from(row.author)[0]}}</span>
      <div class="grow">
        <div class="name-time">
          <b class="clip" :title="row.author">{{row.author}}</b>
          <span v-if="row.at">{{localDay(row.at)===today ? '' : dayName(localDay(row.at),today)+' '}}{{timeName(row.at)}}</span>
          <span v-if="row.tag" class="origin">{{row.tag}}</span>
        </div>
        <p>{{row.text}}</p>
      </div>
    </div>
  </div>
</template>
