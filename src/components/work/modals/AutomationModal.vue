<template>
  <BaseModal :visible="visible" title="自动化/定时任务" :width="560" @close="$emit('close')">
    <div class="automation-placeholder">
      <div class="placeholder-icon">⚙️</div>
      <div class="placeholder-text">自动化定时任务功能开发中...</div>
      <div class="placeholder-desc">后续将支持定时执行AI任务、Cron配置、执行历史等功能</div>
    </div>
  </BaseModal>
</template>

<script setup lang="ts">
import BaseModal from './BaseModal.vue'

defineProps<{ visible: boolean }>()
defineEmits<{ close: [] }>()
</script>

<style scoped>
.automation-placeholder {
  padding: 60px 20px;
  text-align: center;
}

.placeholder-icon {
  font-size: 64px;
  margin-bottom: 16px;
  opacity: 0.5;
}

.placeholder-text {
  font-size: 16px;
  font-weight: 500;
  color: #e6edf3;
  margin-bottom: 8px;
}

.placeholder-desc {
  font-size: 13px;
  color: #6e7681;
}
</style>
