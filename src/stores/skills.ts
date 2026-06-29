/**
 * 技能 Store — 管理技能的创建、编辑、删除、启用
 * 数据持久化到 localStorage
 */
import { ref, computed } from 'vue'
import { defineStore } from 'pinia'

export interface Skill {
  id: string
  name: string
  slug: string
  description: string
  category: string
  content: string
  triggerWords: string[]
  icon: string
  enabled: boolean
  source: 'custom' | 'upload'
  created_at: string
  updated_at: string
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

  function deleteSkill(id: string): void {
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
  }
})
