import { readFileSync } from 'node:fs';
import { parse } from 'vue/compiler-sfc';
import * as vue from 'vue';
import * as platform from '../../../client/platform.ts';
import { componentScript } from './component-script-fixture.mjs';

export function surface(name, icon) {
  const { descriptor } = parse(readFileSync(new URL('../../../client/components/'+name+'.vue', import.meta.url), 'utf8'));
  return componentScript(descriptor, { vue, '../platform':platform, './Icon.vue':{default:icon} }, true);
}
