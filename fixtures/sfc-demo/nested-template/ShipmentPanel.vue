<template>
  <section class="shipment-panel">
    <template v-if="shipment.delayed">
      <p role="alert">Late by {{ shipment.delayDays }} days</p>
    </template>
    <dl class="shipment-facts">
      <dt>Carrier</dt>
      <dd>{{ shipment.carrier.name }}</dd>
      <dt>Weight</dt>
      <dd>{{ shipment.weight }} kg</dd>
    </dl>
    <ol class="shipment-stops">
      <li v-for="stop in shipment.stops" :key="stop.code" class="shipment-stop">
        <strong>{{ stop.city }}</strong>
        <time :datetime="stop.arrivedAt">{{ stop.arrivedAt }}</time>
      </li>
    </ol>
    <a class="shipment-link" :href="shipment.trackingUrl" target="_blank">Track shipment</a>
  </section>
</template>
<script setup>
defineProps({ shipment: { type: Object, required: true } });
</script>
