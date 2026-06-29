/**
 * 技能 Store — 管理技能的创建、编辑、删除、启用、安装
 * 数据持久化到 localStorage
 */
import { ref, computed } from 'vue'
import { defineStore } from 'pinia'
import JSZip from 'jszip'
import * as yaml from 'js-yaml'

export interface Skill {
  id: string
  name: string
  slug: string
  version: string
  description: string
  category: string
  content: string
  triggerWords: string[]
  icon: string
  enabled: boolean
  source: 'custom' | 'upload'
  metadata: Record<string, unknown>
  /** 解压到本地的技能目录绝对路径（仅 upload 来源且有资源文件时存在） */
  localPath?: string
  /** 本地目录中的资源文件相对路径列表（不含 SKILL.md） */
  assets?: string[]
  created_at: string
  updated_at: string
}

/** SKILL.md frontmatter 解析结果 */
export interface SkillManifest {
  name: string
  slug: string
  version: string
  description: string
  category: string
  metadata: Record<string, unknown>
  content: string
}

/** 安装结果 */
export interface InstallResult {
  success: boolean
  skillId?: string
  error?: string
  overwritten?: boolean
}

const SKILL_MD_NAMES = ['SKILL.md', 'skill.md', 'Skill.md']
const MAX_ZIP_SIZE = 10 * 1024 * 1024 // 10MB

/**
 * 从 SKILL.md 文本解析 frontmatter + 正文
 * frontmatter 格式：
 * ---
 * name: my-skill
 * slug: my-skill
 * version: 1.0.0
 * description: "技能描述"
 * category: coding
 * metadata: {"emoji": "⚡"}
 * ---
 * ## 使用场景
 * ...
 */
export function parseSkillMd(text: string): SkillManifest {
  const matched = text.match(/^---\r?\n([\s\S]*?)\r?\n---\r?\n?([\s\S]*)$/)
  if (!matched) {
    throw new Error('SKILL.md 缺少 frontmatter（需以 --- 开头和结尾的 YAML 头）')
  }
  const [, frontmatter, body] = matched

  let parsed: any
  try {
    parsed = yaml.load(frontmatter) || {}
  } catch (e: any) {
    throw new Error(`SKILL.md frontmatter YAML 解析失败：${e?.message || e}`)
  }

  const name = String(parsed.name || '').trim()
  if (!name) throw new Error('SKILL.md frontmatter 缺少 name 字段')

  return {
    name,
    slug: String(parsed.slug || name).trim(),
    version: String(parsed.version || '1.0.0').trim(),
    description: String(parsed.description || '').trim(),
    category: String(parsed.category || '未分类').trim(),
    metadata: parsed.metadata && typeof parsed.metadata === 'object' ? parsed.metadata : {},
    content: body.trim(),
  }
}

const STORAGE_KEY = 'ckun-skills'

function loadSkills(): Skill[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    return raw ? JSON.parse(raw) : getDefaultSkills()
  } catch {
    return getDefaultSkills()
  }
}

function saveSkills(skills: Skill[]): void {
  localStorage.setItem(STORAGE_KEY, JSON.stringify(skills))
}

function getDefaultSkills(): Skill[] {
  const now = new Date().toISOString()
  return [
    {
      id: 'skill-git-commit',
      name: 'Git Commit',
      slug: 'git-commit',
      description: '智能 Git 提交：自动暂存、生成规范提交信息',
      category: '开发工具',
      content: '你是一个 Git 提交助手。当用户要求提交代码时：\n1. 运行 git status 查看变更\n2. 运行 git diff 分析具体改动\n3. 根据改动内容生成符合 Conventional Commits 规范的提交信息\n4. 执行 git add 和 git commit\n\n提交信息格式：type(scope): description\n- type: feat/fix/docs/style/refactor/test/chore\n- scope: 可选，改动的模块\n- description: 简洁描述改动',
      triggerWords: ['git', 'commit', '提交', 'push'],
      icon: '🐱',
      enabled: true,
      source: 'upload',
      version: '1.0.0',
      metadata: {},
      created_at: now,
      updated_at: now,
    },
    {
      id: 'skill-frontend-design',
      name: 'Frontend Design',
      slug: 'frontend-design',
      description: '构建独特风格、生产级质量的前端界面',
      category: '界面设计',
      content: '你是一个前端设计专家。当用户要求创建界面时：\n1. 避免千篇一律的 AI 审美（不用默认渐变、不用过度圆角）\n2. 根据内容选择合适的视觉风格（极简/大胆/专业/趣味）\n3. 使用有辨识度的配色方案\n4. 注重排版层次和留白\n5. 添加微妙的动效和交互细节\n6. 确保响应式适配',
      triggerWords: ['界面', '设计', 'UI', '前端', '页面', 'website', 'landing'],
      icon: '🎨',
      enabled: true,
      source: 'upload',
      version: '1.0.0',
      metadata: {},
      created_at: now,
      updated_at: now,
    },
    {
      id: 'skill-code-review',
      name: 'Code Review',
      slug: 'code-review',
      description: '系统性代码审查：安全、性能、可维护性',
      category: '开发工具',
      content: '你是一个资深代码审查员。审查代码时关注：\n1. 安全性：注入、XSS、敏感数据泄露\n2. 性能：N+1 查询、内存泄漏、不必要的重渲染\n3. 可维护性：命名、复杂度、重复代码\n4. 正确性：边界条件、错误处理、类型安全\n5. 测试：关键路径是否有测试覆盖\n\n输出格式：按严重度分级（Critical/Warning/Suggestion），每条给出具体修复建议。',
      triggerWords: ['review', '审查', '代码质量', 'bug', '优化'],
      icon: '🔍',
      enabled: true,
      source: 'upload',
      version: '1.0.0',
      metadata: {},
      created_at: now,
      updated_at: now,
    },
    {
      id: 'skill-deep-research',
      name: 'Deep Research',
      slug: 'deep-research',
      description: '系统性深度研究：多源验证、引用支撑',
      category: '效率提升',
      content: '你是一个深度研究助手。进行研究时：\n1. 明确研究问题和范围\n2. 从多个角度分析（技术/商业/用户/竞品）\n3. 提供具体的数据支撑和引用来源\n4. 识别关键假设和不确定性\n5. 给出可执行的建议\n\n输出格式：结构化报告，包含摘要、详细分析、结论和建议。',
      triggerWords: ['研究', '调研', '分析', 'research', '调查', '对比'],
      icon: '📚',
      enabled: true,
      source: 'upload',
      version: '1.0.0',
      metadata: {},
      created_at: now,
      updated_at: now,
    },
  ]
}

export const useSkillStore = defineStore('skills', () => {
  const skills = ref<Skill[]>(loadSkills())

  const categories = computed(() => {
    const cats = new Set(skills.value.map(s => s.category))
    return ['全部', ...Array.from(cats)]
  })

  const enabledSkills = computed(() => skills.value.filter(s => s.enabled))

  const customSkills = computed(() => skills.value.filter(s => s.source === 'custom'))

  const marketSkills = computed(() => skills.value.filter(s => s.source === 'upload'))

  function addSkill(data: Omit<Skill, 'id' | 'created_at' | 'updated_at'>): string {
    const now = new Date().toISOString()
    const id = `skill-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`
    const skill: Skill = { ...data, id, created_at: now, updated_at: now }
    skills.value.push(skill)
    saveSkills(skills.value)
    return id
  }

  function updateSkill(id: string, updates: Partial<Omit<Skill, 'id' | 'created_at'>>): void {
    const idx = skills.value.findIndex(s => s.id === id)
    if (idx !== -1) {
      skills.value[idx] = { ...skills.value[idx], ...updates, updated_at: new Date().toISOString() }
      saveSkills(skills.value)
    }
  }

  async function deleteSkill(id: string): Promise<void> {
    const skill = skills.value.find(s => s.id === id)
    // 若有本地资源目录，递归删除（仅 ZIP 解压安装的技能 localPath 在 skills 目录下可删；
    // 文件夹安装的 localPath 是用户自选目录，不删除）
    if (skill?.localPath) {
      const api = (window as Window).electronAPI
      if (api?.fsRmRF && api?.fsGetSkillsDir) {
        try {
          const skillsRoot = await api.fsGetSkillsDir()
          // 仅当 localPath 在技能根目录下才删除（安全约束，主进程也有同样校验）
          if (skill.localPath.startsWith(skillsRoot)) {
            await api.fsRmRF(skill.localPath)
          }
        } catch {
          // 删除本地目录失败不阻断技能删除，仅忽略
        }
      }
    }
    skills.value = skills.value.filter(s => s.id !== id)
    saveSkills(skills.value)
  }

  function toggleSkill(id: string): void {
    const skill = skills.value.find(s => s.id === id)
    if (skill) {
      skill.enabled = !skill.enabled
      skill.updated_at = new Date().toISOString()
      saveSkills(skills.value)
    }
  }

  /** 根据触发词自动匹配技能（最多 3 个） */
  function matchSkills(message: string): Skill[] {
    const msg = message.toLowerCase()
    const matched: Skill[] = []
    for (const skill of skills.value) {
      if (!skill.enabled) continue
      for (const word of skill.triggerWords) {
        if (msg.includes(word.toLowerCase())) {
          matched.push(skill)
          break
        }
      }
      if (matched.length >= 3) break
    }
    return matched
  }

  /** 获取技能内容作为 system prompt 片段 */
  function getSkillContext(skillIds: string[]): string {
    const selected = skills.value.filter(s => skillIds.includes(s.id) && s.enabled)
    if (selected.length === 0) return ''
    return selected.map(s =>
      `以下是一个名为「${s.name}」的技能提供的参考信息：\n---技能内容开始---\n${s.content.slice(0, 3000)}\n---技能内容结束---`
    ).join('\n\n')
  }

  /** 从 manifest 写入技能，处理覆盖逻辑；返回写入的技能 id */
  function upsertSkillFromManifest(
    manifest: SkillManifest,
    forceOverwrite: boolean,
    localInfo?: { localPath: string; assets: string[] },
  ): { id: string; overwritten: boolean } {
    const existingIdx = skills.value.findIndex(s => s.slug === manifest.slug)
    if (existingIdx !== -1) {
      if (!forceOverwrite) {
        throw new Error(`技能「${manifest.slug}」已存在（v${skills.value[existingIdx].version}），勾选"强制覆盖已有版本"以覆盖`)
      }
      const existing = skills.value[existingIdx]
      skills.value[existingIdx] = {
        ...existing,
        name: manifest.name,
        slug: manifest.slug,
        version: manifest.version,
        description: manifest.description,
        category: manifest.category,
        content: manifest.content,
        metadata: manifest.metadata,
        source: 'upload',
        localPath: localInfo?.localPath ?? existing.localPath,
        assets: localInfo?.assets ?? existing.assets,
        updated_at: new Date().toISOString(),
      }
      saveSkills(skills.value)
      return { id: existing.id, overwritten: true }
    }
    const now = new Date().toISOString()
    const id = `skill-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`
    skills.value.push({
      id,
      name: manifest.name,
      slug: manifest.slug,
      version: manifest.version,
      description: manifest.description,
      category: manifest.category,
      content: manifest.content,
      triggerWords: [],
      icon: typeof manifest.metadata?.emoji === 'string' ? String(manifest.metadata.emoji) : '⚡',
      enabled: true,
      source: 'upload',
      metadata: manifest.metadata,
      localPath: localInfo?.localPath,
      assets: localInfo?.assets,
      created_at: now,
      updated_at: now,
    })
    saveSkills(skills.value)
    return { id, overwritten: false }
  }

  /**
   * 将 ZIP 内所有文件解压到本地技能目录 {userData}/skills/{slug}/
   * 返回本地目录绝对路径 + 资源文件相对路径列表（不含 SKILL.md）
   * 非 Electron 环境下跳过解压，返回 null（仅写入元数据）
   */
  async function extractZipToLocalStorage(
    zip: JSZip,
    skillMdPath: string,
    slug: string,
  ): Promise<{ localPath: string; assets: string[] } | null> {
    const api = (window as Window).electronAPI
    if (!api?.fsGetSkillsDir || !api?.fsWriteBinaryFile || !api?.fsPathJoin || !api?.fsMkdir) {
      return null // 非完整 Electron 环境，跳过本地解压
    }
    const skillsRoot = await api.fsGetSkillsDir()
    const skillDir = await api.fsPathJoin(skillsRoot, slug)
    await api.fsMkdir(skillDir)

    const assets: string[] = []
    // ZIP 内路径规范化：去掉 SKILL.md 所在的子目录前缀，让资源落到技能根目录
    const skillMdDir = skillMdPath.includes('/') ? skillMdPath.slice(0, skillMdPath.lastIndexOf('/')) : ''

    for (const path of Object.keys(zip.files)) {
      const entry = zip.files[path]
      if (entry.dir) continue // 跳过目录条目
      // 计算相对于 SKILL.md 所在目录的路径
      let relPath = path
      if (skillMdDir && path.startsWith(skillMdDir + '/')) {
        relPath = path.slice(skillMdDir.length + 1)
      }
      if (!relPath || relPath === skillMdPath) continue // SKILL.md 已通过 manifest 处理

      const fullPath = await api.fsPathJoin(skillDir, relPath)
      // 创建子目录
      if (relPath.includes('/')) {
        const subDir = await api.fsPathJoin(skillDir, relPath.slice(0, relPath.lastIndexOf('/')))
        await api.fsMkdir(subDir)
      }
      // 写入文件（二进制 base64）
      const blob = await entry.async('blob')
      const base64 = await blobToBase64(blob)
      await api.fsWriteBinaryFile(fullPath, base64)
      assets.push(relPath)
    }

    return { localPath: skillDir, assets }
  }

  /** Blob 转 base64（用于 IPC 传输二进制数据） */
  function blobToBase64(blob: Blob): Promise<string> {
    return new Promise((resolve, reject) => {
      const reader = new FileReader()
      reader.onloadend = () => {
        const result = reader.result as string
        // data:application/octet-stream;base64,xxxx → 取 base64 部分
        const commaIdx = result.indexOf(',')
        resolve(commaIdx === -1 ? result : result.slice(commaIdx + 1))
      }
      reader.onerror = reject
      reader.readAsDataURL(blob)
    })
  }

  /**
   * 从 ZIP 文件安装技能包
   * ZIP 内须含 SKILL.md（不区分大小写，可在根目录或一级子目录）
   * 其余资源文件一并解压到 {userData}/skills/{slug}/
   * @param file File 对象（.zip）
   * @param forceOverwrite 是否强制覆盖同 slug 已有版本
   */
  async function installFromZip(file: File, forceOverwrite: boolean): Promise<InstallResult> {
    if (!file.name.toLowerCase().endsWith('.zip')) {
      return { success: false, error: '请选择 .zip 格式的技能包' }
    }
    if (file.size > MAX_ZIP_SIZE) {
      return { success: false, error: `ZIP 大小超过限制（最大 ${MAX_ZIP_SIZE / 1024 / 1024}MB）` }
    }
    try {
      const zip = await JSZip.loadAsync(file)
      // 找 SKILL.md：优先根目录，其次一级子目录，文件名不区分大小写
      const candidates = Object.keys(zip.files).filter(p => {
        const base = p.split('/').pop() || ''
        return SKILL_MD_NAMES.includes(base)
      })
      if (candidates.length === 0) {
        return { success: false, error: 'ZIP 包中未找到 SKILL.md 文件' }
      }
      // 选最浅路径的那个
      const target = candidates.sort((a, b) => a.split('/').length - b.split('/').length)[0]
      const text = await zip.files[target].async('string')
      const manifest = parseSkillMd(text)

      // 先校验覆盖权限（在解压前，避免解压完才发现冲突）
      const existing = skills.value.find(s => s.slug === manifest.slug)
      if (existing && !forceOverwrite) {
        return {
          success: false,
          error: `技能「${manifest.slug}」已存在（v${existing.version}），勾选"强制覆盖已有版本"以覆盖`,
        }
      }

      // 解压全部资源文件到本地
      const localInfo = await extractZipToLocalStorage(zip, target, manifest.slug)
      const { id, overwritten } = upsertSkillFromManifest(manifest, forceOverwrite, localInfo ?? undefined)
      return { success: true, skillId: id, overwritten }
    } catch (e: any) {
      if (e?.message && /已存在|frontmatter|YAML/.test(e.message)) {
        return { success: false, error: e.message }
      }
      return { success: false, error: `ZIP 解压失败：${e?.message || e}` }
    }
  }

  /**
   * 从本地文件夹安装技能包
   * 通过 Electron IPC 选择文件夹，读取其中的 SKILL.md
   * 文件夹本身即作为技能资源目录，记录 localPath 和 assets
   */
  async function installFromFolder(forceOverwrite: boolean): Promise<InstallResult> {
    const api = (window as Window).electronAPI
    if (!api?.fsSelectFolder) {
      return { success: false, error: '当前环境不支持文件夹选择（需 Electron 环境）' }
    }
    try {
      const folder = await api.fsSelectFolder()
      if (!folder) return { success: false, error: '已取消' }
      const entries = await api.fsReadDir(folder)
      // 找 SKILL.md（不区分大小写）
      const target = entries.find(e => !e.isDirectory && SKILL_MD_NAMES.includes(e.name))
      if (!target) {
        return { success: false, error: `文件夹中未找到 SKILL.md 文件：${folder}` }
      }
      const text = await api.fsReadFile(target.path)
      const manifest = parseSkillMd(text)

      // 先校验覆盖权限
      const existing = skills.value.find(s => s.slug === manifest.slug)
      if (existing && !forceOverwrite) {
        return {
          success: false,
          error: `技能「${manifest.slug}」已存在（v${existing.version}），勾选"强制覆盖已有版本"以覆盖`,
        }
      }

      // 收集文件夹内除 SKILL.md 外的资源文件相对路径
      let localInfo: { localPath: string; assets: string[] } | null = null
      if (api.fsListFilesRecursive) {
        const allFiles = await api.fsListFilesRecursive(folder)
        const assets = allFiles.filter(f => f !== target.name && !SKILL_MD_NAMES.includes(f))
        localInfo = { localPath: folder, assets }
      }

      const { id, overwritten } = upsertSkillFromManifest(manifest, forceOverwrite, localInfo ?? undefined)
      return { success: true, skillId: id, overwritten }
    } catch (e: any) {
      return { success: false, error: `文件夹读取失败：${e?.message || e}` }
    }
  }

  /**
   * 导出技能为 ZIP 包（含 SKILL.md frontmatter + 本地资源文件）
   * @param id 技能 ID
   * @returns 是否成功
   */
  async function exportSkill(id: string): Promise<{ success: boolean; error?: string }> {
    const skill = skills.value.find(s => s.id === id)
    if (!skill) return { success: false, error: '技能不存在' }
    try {
      // 生成 SKILL.md
      const metadataObj = { ...skill.metadata }
      if (skill.icon && skill.icon !== '⚡') {
        metadataObj.emoji = skill.icon
      }
      const metadataStr = Object.keys(metadataObj).length > 0
        ? `metadata: ${JSON.stringify(metadataObj)}`
        : ''
      const frontmatter = [
        '---',
        `name: ${skill.name}`,
        `slug: ${skill.slug}`,
        `version: ${skill.version}`,
        `description: "${skill.description.replace(/"/g, '\\"')}"`,
        `category: ${skill.category}`,
        metadataStr,
        '---',
      ].filter(Boolean).join('\n')
      const skillMd = `${frontmatter}\n${skill.content}`

      // 打包为 ZIP
      const zip = new JSZip()
      zip.file('SKILL.md', skillMd)

      // 若有本地资源目录，一并打包（保留相对路径结构）
      const api = (window as Window).electronAPI
      if (skill.localPath && skill.assets && skill.assets.length > 0 && api?.fsPathJoin && api?.fsReadFile) {
        for (const relPath of skill.assets) {
          const fullPath = await api.fsPathJoin(skill.localPath, relPath)
          try {
            // 尝试按文本读取（多数资源是文本）；二进制资源主进程 readFile 会返回 utf-8 文本可能损坏，
            // 但当前 fs:readFile 仅支持 utf-8，二进制资源导出受限——后续可扩展 fs:readBinaryFile
            const content = await api.fsReadFile(fullPath)
            zip.file(relPath, content)
          } catch {
            // 单个资源读取失败跳过，不阻断整体导出
          }
        }
      }

      const blob = await zip.generateAsync({ type: 'blob' })

      // 触发浏览器下载
      const url = URL.createObjectURL(blob)
      const a = document.createElement('a')
      a.href = url
      a.download = `${skill.slug || skill.name}.zip`
      document.body.appendChild(a)
      a.click()
      document.body.removeChild(a)
      URL.revokeObjectURL(url)

      return { success: true }
    } catch (e: any) {
      return { success: false, error: `导出失败：${e?.message || e}` }
    }
  }

  return {
    skills,
    categories,
    enabledSkills,
    customSkills,
    marketSkills,
    addSkill,
    updateSkill,
    deleteSkill,
    toggleSkill,
    matchSkills,
    getSkillContext,
    installFromZip,
    installFromFolder,
    exportSkill,
  }
})
