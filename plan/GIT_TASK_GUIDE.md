# Git 任务指南

---

## 一、分支与口令

**分支一览**

| 分支      | 作用                      | 从哪来              | 流向        |
| --------- | ------------------------- | ------------------- | ----------- |
| `dev`     | 开发主线                  | —                   | → `release` |
| `release` | 预发布分支，承接 dev 验收 | `dev`               | → `main`    |
| `main`    | 正式版                    | `release`（白名单） | —           |
| `test`    | 实验分支，独立            | —                   | —           |
| `web-dev` | 网页开发                  | `web`               | → `web`     |
| `web`     | 网页正式版                | `web-dev`           | —           |
| `ide-dev` | 插件开发                  | `ide`               | → `ide`     |
| `ide`     | 插件正式版                | `ide-dev`           | —           |

开发分支与正式分支之间没有自动同步：`web`、`ide` 由对应的开发分支手动搬过去，`main` 由 `release` 按白名单搬过去。

**口令一览**

明确点名的分支优先。各工作区独立检查、提交并推送到同名远端分支。没有改动时不创建空提交，仍需核对远端是否已同步。

记一句话：**说「开发」就是开发分支，说正式名字就是正式分支，什么都不说就是 `dev`。**

| 我说                  | 它干什么                                                  |
| --------------------- | --------------------------------------------------------- |
| **git 任务**          | 提交所有改动 → 推 `dev`（**默认**，不说别的就用它）       |
| **实验 git 任务**     | 提交所有改动 → 推 `test`                                  |
| **发布 git 任务**     | 提交所有改动 → 推 `release`                               |
| **网页开发 git 任务** | 提交所有改动 → 推 `web-dev`                               |
| **网页 git 任务**     | 提交所有改动 → 推 `web`                                   |
| **插件开发 git 任务** | 提交所有改动 → 推 `ide-dev`                               |
| **插件 git 任务**     | 提交所有改动 → 推 `ide`                                   |
| **开发 git 任务**     | 依次处理 `dev`、`ide-dev`、`web-dev`，不含 `test`         |
| **所有开发 git 任务** | 提交所有改动 → 依次推 `dev`、`test`、`web-dev`、`ide-dev` |
| **同步 git 任务**     | 预留 `dev` → `release` → `main`，暂不执行                 |
| **全部 git 任务**     | 提交所有改动 → 除 `main` 外的所有分支一起推               |

`所有开发 git 任务` 只覆盖四个开发/实验分支（`dev`、`test`、`web-dev`、`ide-dev`），不动 `release` 与 `main`、`web`、`ide` 三个正式分支。

「发布 git 任务」只提交 `release` 自身改动。「全部 git 任务」不包含 `main`，也不执行跨分支同步。

---

## 二、手动提交（自己来）

**先看改了啥**

```bash
git status
git diff --stat
```

**提交并推 dev（最常用）**

以下示例中，`COMMIT_MESSAGE_FILE` 指向工作区外的双语提交信息文件。暂存后按文末格式填入实际统计再提交。

```bash
git add -A
git commit -F "$COMMIT_MESSAGE_FILE"
git push origin dev
```

需要排除特定未完成文件时，改用显式路径 `git add -- <路径...>`，不要使用 `git add -A`。

**代理没开导致推送失败时，临时跳过代理**

```bash
git -c http.proxy= -c https.proxy= push origin dev
```

---

## 三、多工作区与分支切换

`release`、`test`、`web-dev`、`web`、`ide-dev`、`ide` 各自检出在独立工作区里（`temp/release-worktree`、`temp/test-worktree`、`temp/web-dev-worktree`、`temp/web-pages-worktree`、`temp/ide-dev-worktree`、`temp/ide-worktree`），主工作区不能直接 `git checkout` 它们，应在对应工作区里操作：

```bash
git worktree list
git -C temp/ide-dev-worktree status
```

清理 `temp/` 目录时，必须保留上述全部活跃工作区目录，不得误删。

---

## 四、分阶段同步（尚未启用）

计划按 `dev` → `release` → `main` 分两次推进：先将指定开发提交送入预发布分支验收，通过后再以已验收的 `release` 提交为来源，按白名单更新 `main`。禁止跳过 `release`。

当前未实现该流程。收到「同步 git 任务」时只报告状态，等待具体阶段、来源提交、白名单和授权明确后再执行。开发分支的提交和推送不会启动同步。

候选白名单（仅供后续核对）：`assets/`、`crates/`、`dev_docs/`、`README-i18n/`、`scripts/`、`src/`、`AGENTS.md`、`Cargo.lock`、`Cargo.toml`、`LICENSE`、`README.md`、`rustfmt.toml`。

---

## 五、常用补救命令

**提交信息写错了（尚未推送）**

```bash
git commit --amend -F "$COMMIT_MESSAGE_FILE"
```

**撤回最近一次本地提交（保留改动在工作区）**

```bash
git reset --soft HEAD~1
```

**推送被拒（远端有新提交），先同步再推**

```bash
git -c http.proxy= -c https.proxy= fetch origin
git rebase origin/dev
git push origin dev
```

**查看历史与改动摘要**

```bash
git log --oneline -5
git show --stat <提交号>
```

---

## 六、提交信息格式（双语）

提交信息以**一行英文标题**开头，空一行后接英文、中文两部分正文，两部分之间用单独一行 `---` 分隔。

标题用祈使句英文概括本次提交，与中文「提交总结」对应；不加 `feat:` 等类型前缀，类型由正文分节体现。本格式适用于所有分支。

**英文部分**

```markdown
Add the runtime memory cache core and unify rich-text parsing

# Commit Log

## Overview

- Committed at: 年/月/日 时:分
- Summary:
- Changes:
  + 0
  - 0
- Main files:
（文件树）

## Details

### Feat

- 子内容

### Fix

- 子内容
```

**中文部分**

```markdown
# 提交日志

## 信息总览

- 提交时间：年/月/日 时:分
- 提交总结：
- 修改数量：
  + 0
  - 0
- 主要文件：
（文件树）

## 详细信息

### 新增

- 子内容

### 修复

- 子内容
```

**书写要点**

- 首行是一行英文祈使句标题，空一行后再写 `# Commit Log`；不使用 emoji。
- 英文子标题按下方类型表首字母大写（`Feat`、`Fix`、`Docs`……）；中文子标题用对应中文（`新增`、`修复`、`文档`……），没有内容的分类整节省略，不留空标题。
- `修改数量` 的 `+` / `-` 填 `git diff --cached --numstat` 的精确汇总；`主要文件` 用文件树列出本次改动文件。
- `Details` / `详细信息` **像人类工程师写更新说明一样按模块概括核心改动与目的**，清晰易读，不要机械堆砌逐行流水账。

**类型顺序对照**

| 英文       | 中文     | 适用内容                   |
| ---------- | -------- | -------------------------- |
| `feat`     | 新增     | 新功能、新接口             |
| `fix`      | 修复     | 修正已有行为中的缺陷       |
| `docs`     | 文档     | 文档、教程、示例说明       |
| `refactor` | 重构     | 调整实现，保持对外行为     |
| `perf`     | 优化     | 性能、内存或资源占用改善   |
| `test`     | 测试     | 测试用例、夹具、测试工具   |
| `style`    | 格式     | 排版、缩进等非行为变化     |
| `build`    | 构建     | 依赖、编译、打包配置       |
| `ci`       | 持续集成 | 自动检查、构建及发布工作流 |
| `chore`    | 杂项     | 不属于上述类型的维护工作   |
| `revert`   | 回退     | 撤销既有变化               |

---

## 七、提交完成后的汇报方式（给人看，自然简洁）

完成 Git 提交或推送后，**像人类工程师同步进度一样直接说重点**，不要堆砌冗长的机械检查表、套话或逐条命令回显。说清四件事即可：

1. **结果与标识**：提交到了哪个分支、新提交号（短 SHA 即可，需要时附完整 SHA）、是否已推送到远端。
2. **做了什么**：用几条简短自然的话概括本次提交包含的核心内容。
3. **改动规模**：提交了多少个文件、增删多少行。
4. **现场状态**：工作区是否已干净；如果按要求排除了某些未暂存文件，顺带提一句它们保持原样未动即可。

只有在遇到真实异常或阻塞（如分支不符、存在计划外文件、空白检查失败、推送报错）时，才展开报错详情和可选方案请示决策。
