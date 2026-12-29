<script setup generic="T extends Item<string>" lang="ts">
import { computed, ref } from "vue";
import type { Item } from "./item";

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
  <input v-model="query" placeholder="Search" />
  <button v-for="item in visible" :key="item.id" @click="pick(item)">{{ item.label }}</button>
</template>
