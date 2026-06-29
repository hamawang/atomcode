<template>
  <div class="statusbar">
    <div class="statusbar-item clickable">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="12" height="12"><circle cx="12" cy="12" r="4"/><line x1="1.05" y1="4.5" x2="8.5" y2="8.5"/><line x1="1.05" y1="19.5" x2="8.5" y2="15.5"/><line x1="22.95" y1="4.5" x2="15.5" y2="8.5"/><line x1="22.95" y1="19.5" x2="15.5" y2="15.5"/></svg>
      master
    </div>
    <div class="statusbar-item clickable">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" width="12" height="12"><polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 1 1-2.12-9.36L23 10"/></svg>
      Synced
    </div>
    <div class="statusbar-spacer"></div>
    <div class="statusbar-item">
      <span class="statusbar-dot green"></span>
      Connected
    </div>
    <div class="statusbar-item">UTF-8</div>
    <div class="statusbar-item">Spaces: 4</div>
  </div>
</template>

<style scoped>
.statusbar {
  height: 22px;
  background: #007acc;
  display: flex;
  align-items: center;
  padding: 0 8px;
  font-size: 11px;
  color: #ffffff;
  flex-shrink: 0;
  gap: 2px;
  font-family: var(--font-sans);
}

.statusbar-item {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 0 6px;
  height: 100%;
  cursor: default;
}

.statusbar-item.clickable {
  cursor: pointer;
}

.statusbar-item.clickable:hover {
  background: rgba(255,255,255,0.12);
}

.statusbar-spacer { flex: 1; }

.statusbar-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
}

.statusbar-dot.green {
  background: #ffffff;
}
</style>
