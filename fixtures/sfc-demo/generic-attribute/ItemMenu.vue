<script setup lang="ts" generic="T extends Item<number>">
import { computed, onMounted, ref } from "vue";
import type { Item } from "./item";

onMounted(() => emit("clear"));

const props = defineProps<{ items: T[]; selected?: string }>();
const emit = defineEmits<{ pick: [item: T]; clear: [] }>();

const query = ref("");
const visible = computed(() => {
  const text = query.value.trim().toLowerCase();
  if (!text) return props.items;
  return props.items.filter((item) => item.label.toLowerCase().includes(text));
});

function pick(item: T) {
  query.value = "";
  emit("pick", item);
}
</script>

<template>
  <ul role="menu">
    <li v-for="item in visible" :key="item.id" role="menuitem" @click="pick(item)">
      {{ item.label }}
    </li>
  </ul>
</template>
