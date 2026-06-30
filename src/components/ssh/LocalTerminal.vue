<template>
  <div class="local-terminal" ref="containerRef"></div>
</template>

<script setup lang="ts">
import { ref, onMounted, onUnmounted, watch } from 'vue'
import { Terminal } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import { WebLinksAddon } from '@xterm/addon-web-links'
import '@xterm/xterm/css/xterm.css'

const props = defineProps<{
  ptyId: string
  visible: boolean
}>()

const emit = defineEmits<{
  exit: [exitCode: number]
}>()

const containerRef = ref<HTMLElement | null>(null)
let terminal: Terminal | null = null
let fitAddon: FitAddon | null = null
let unsubData: (() => void) | null = null
let unsubExit: (() => void) | null = null
let resizeObserver: ResizeObserver | null = null
let contextMenuHandler: ((e: Event) => void) | null = null

onMounted(() => {
  if (!containerRef.value || !window.electronAPI) return

  const api = window.electronAPI
  const id = props.ptyId

  // 创建 xterm 实例
  terminal = new Terminal({
    theme: {
      background: '#0d1117',
      foreground: '#e6edf3',
      cursor: '#58a6ff',
      cursorAccent: '#0d1117',
      selectionBackground: '#264f78',
      black: '#0d1117',
      red: '#f85149',
      green: '#3fb950',
      yellow: '#d29922',
      blue: '#58a6ff',
      magenta: '#bc8cff',
      cyan: '#39d2c0',
      white: '#e6edf3',
      brightBlack: '#6e7681',
      brightRed: '#ff7b72',
      brightGreen: '#7ee787',
      brightYellow: '#e3b341',
      brightBlue: '#79c0ff',
      brightMagenta: '#d2a8ff',
      brightCyan: '#56d4dd',
      brightWhite: '#f0f6fc',
    },
    fontSize: 14,
    fontFamily: "'JetBrains Mono', 'Fira Code', 'Cascadia Code', 'Consolas', monospace",
    cursorBlink: true,
    cursorStyle: 'block',
    scrollback: 5000,
    allowProposedApi: true,
    rightClickSelectsWord: true,
  })

  fitAddon = new FitAddon()
  terminal.loadAddon(fitAddon)
  terminal.loadAddon(new WebLinksAddon())

  terminal.open(containerRef.value)

  // 适应容器大小
  fitAddon.fit()

  // 通知 PTY 当前终端尺寸
  api.ptyResize(id, terminal.cols, terminal.rows)

  // 监听 PTY 数据
  unsubData = api.onPtyData(({ id: ptyId, data }) => {
    if (ptyId === id) {
      terminal?.write(data)
    }
  })

  // 监听 PTY 退出
  unsubExit = api.onPtyExit(({ id: ptyId, exitCode }) => {
    if (ptyId === id) {
      terminal?.write(`\r\n\x1b[33m[Process exited with code ${exitCode}]\x1b[0m\r\n`)
      emit('exit', exitCode)
    }
  })

  // 终端输入 → PTY
  terminal.onData((data) => {
    api.ptyWrite(id, data)
  })

  // 右键复制/粘贴: 有选中文本则复制，无选中则粘贴
  contextMenuHandler = (e: Event) => {
    e.preventDefault()
    const sel = terminal?.getSelection()
    if (sel) {
      navigator.clipboard.writeText(sel).then(() => {
        terminal?.clearSelection()
      })
    } else {
      navigator.clipboard.readText().then(text => {
        if (text) {
          api.ptyWrite(id, text)
          terminal?.focus()
        }
      }).catch(() => {})
    }
  }
  terminal.element?.addEventListener('contextmenu', contextMenuHandler)

  // 监听容器大小变化
  resizeObserver = new ResizeObserver(() => {
    if (!terminal || !fitAddon || !props.visible) return
    fitAddon.fit()
    api.ptyResize(id, terminal.cols, terminal.rows)
  })
  resizeObserver.observe(containerRef.value)
})

onUnmounted(() => {
  if (contextMenuHandler && terminal?.element) {
    terminal.element.removeEventListener('contextmenu', contextMenuHandler)
  }
  resizeObserver?.disconnect()
  unsubData?.()
  unsubExit?.()
  if (props.ptyId && window.electronAPI) {
    window.electronAPI.ptyDestroy(props.ptyId)
  }
  terminal?.dispose()
})

// 可见性变化时重新适配
watch(
  () => props.visible,
  (visible) => {
    if (visible && fitAddon) {
      setTimeout(() => {
        fitAddon!.fit()
        if (window.electronAPI && terminal) {
          window.electronAPI.ptyResize(props.ptyId, terminal.cols, terminal.rows)
        }
      }, 50)
    }
  },
)

defineExpose({
  focus: () => terminal?.focus(),
})
</script>

<style scoped>
.local-terminal {
  width: 100%;
  height: 100%;
  padding: 4px;
}

.local-terminal :deep(.xterm) {
  height: 100%;
}

.local-terminal :deep(.xterm-viewport) {
  overflow-y: auto;
}
</style>
