/**
 * Monaco Editor Workers 配置
 * 在 main.ts 中 import 此文件 (必须在 Monaco 使用前)
 */
import * as monaco from 'monaco-editor'
import editorWorker from 'monaco-editor/esm/vs/editor/editor.worker?worker'
import jsonWorker from 'monaco-editor/esm/vs/language/json/json.worker?worker'
import cssWorker from 'monaco-editor/esm/vs/language/css/css.worker?worker'
import htmlWorker from 'monaco-editor/esm/vs/language/html/html.worker?worker'
import tsWorker from 'monaco-editor/esm/vs/language/typescript/ts.worker?worker'

self.MonacoEnvironment = {
  getWorker(_: string, label: string) {
    if (label === 'json') return new jsonWorker()
    if (label === 'css' || label === 'scss' || label === 'less') return new cssWorker()
    if (label === 'html' || label === 'handlebars' || label === 'razor') return new htmlWorker()
    if (label === 'typescript' || label === 'javascript') return new tsWorker()
    return new editorWorker()
  },
}

monaco.editor.defineTheme('ckun-dark', {
  base: 'vs-dark',
  inherit: true,
  rules: [
    { token: 'comment', foreground: '6e7681' },
    { token: 'keyword', foreground: 'ff7b72' },
    { token: 'string', foreground: 'a5d6ff' },
    { token: 'number', foreground: '79c0ff' },
    { token: 'type', foreground: 'ffa657' },
  ],
  colors: {
    'editor.background': '#1e1e1e',
    'editor.foreground': '#d4d4d4',
    'editorLineNumber.foreground': '#858585',
    'editorLineNumber.activeForeground': '#c6c6c6',
    'editor.selectionBackground': '#264f78',
    'editor.lineHighlightBackground': '#2a2a2a',
    'editorCursor.foreground': '#aeafad',
    'editorWhitespace.foreground': '#3e3e42',
    'editorIndentGuide.background': '#3e3e42',
    'editorIndentGuide.activeBackground': '#6e6e6e',
    'editorGutter.background': '#1e1e1e',
    'editorWidget.background': '#252526',
    'editorWidget.border': '#3e3e42',
    'editorSuggestWidget.background': '#252526',
    'editorSuggestWidget.border': '#3e3e42',
    'editorSuggestWidget.selectedBackground': '#094771',
    'minimap.background': '#1e1e1e',
  },
})

monaco.editor.setTheme('ckun-dark')

export default monaco
