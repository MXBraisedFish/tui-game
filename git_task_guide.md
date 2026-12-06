# Git 任务指南

---

## 一、分支与口令

**分支一览**

| 分支      | 作用                             | 从哪来              | 流向        |
| --------- | -------------------------------- | ------------------- | ----------- |
| `dev`     | 开发主线                         | —                   | → `release` |
| `release` | 实验版，main 与 dev 之间的过渡版 | `dev`               | → `main`    |
| `main`    | 正式版                           | `release`（白名单） | —           |
| `test`    | 实验分支，独立                   | —                   | —           |
| `web-dev` | 网页开发                         | `web`               | → `web`     |
| `web`     | 网页正式版                       | `web-dev`           | —           |
| `ide-dev` | 插件开发                         | `ide`               | → `ide`     |
| `ide`     | 插件正式版                       | `ide-dev`           | —           |

开发分支与正式分支之间没有自动同步：`web`、`ide` 由对应的开发分支手动搬过去，`main` 由 `release` 按白名单搬过去。

**口令一览**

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
| **所有开发 git 任务** | 提交所有改动 → 依次推 `dev`、`test`、`web-dev`、`ide-dev` |
| **同步 git 任务**     | 提交所有改动 → 推 `dev` → 白名单同步到 `main`             |
| **全部 git 任务**     | 提交所有改动 → 除 `main` 外的所有分支一起推               |

`所有开发 git 任务` 只覆盖四个开发/实验分支（`dev`、`test`、`web-dev`、`ide-dev`），不动 `release` 与 `main`、`web`、`ide` 三个正式分支。

`main` 只能通过「同步 git 任务」按白名单推进，不随「全部 git 任务」改动。

---

## 二、手动提交（自己来）

**先看改了啥**

```bash
git status
git diff --stat
```

**提交并推 dev（最常用）**

```bash
git add -A
git commit -m "这次改了什么"
git push origin dev
```

**提交并推 test（web 就换成 web）**

```bash
git add -A
git commit -m "这次改了什么"
git push origin test
```

**代理没开的时候，推送会失败，用这行绕过去**

```bash
git -c http.proxy= -c https.proxy= push origin dev
```

---

## 三、切换分支

**看现在在哪、有哪些分支**

```bash
git branch -a
```

**切分支**

```bash
git checkout dev
git checkout main
git checkout test
git checkout web
```

`release`、`web-dev`、`web`、`ide-dev`、`ide` 各自检出在独立工作区里（`temp/release-worktree`、`temp/web-dev-worktree`、`temp/web-pages-worktree`、`temp/ide-dev-worktree`、`temp/ide-worktree`），主工作区不能直接 `git checkout` 它们，要在对应工作区里操作：

```bash
git worktree list
git -C temp/ide-dev-worktree status
```

**有没提交的改动时，切换前先存起来，回头再拿出来**

```bash
git stash
git checkout main
git stash pop
```

---

## 四、把 dev 同步到 main（白名单）

main 只留这些：`assets/`、`crates/`、`dev_docs/`、`README-i18n/`、`scripts/`、`src/`、`Cargo.lock`、`Cargo.toml`、`LICENSE`、`README.md`、`rustfmt.toml`

**用临时工作区操作，不影响当前目录（不用切分支）**

```bash
# 1. 拉一个临时工作区出来检出 main
git worktree add temp\main-worktree main

# 2. 把 dev 的白名单内容搬过去
git -C temp\main-worktree checkout dev -- assets crates dev_docs README-i18n scripts src Cargo.lock Cargo.toml LICENSE README.md rustfmt.toml

# 3. 删掉 main 里不该有的东西（报错说找不到就说明本来没有，不用管）
git -C temp\main-worktree rm -r -q .github .gitignore .gitattributes test_package build.rs

# 4. 提交并推送（提交信息按上面的统一格式书写，不用 chore: 之类的类型前缀）
git -C temp\main-worktree commit -F <消息文件>
git -C temp\main-worktree -c http.proxy= -c https.proxy= push origin main

# 5. 收工，把临时工作区删掉
git worktree remove temp\main-worktree --force
git worktree prune
```

**查一下临时工作区还在不在**

```bash
git worktree list
```

---

## 五、常用的补救命令

**提交信息写错了，还没推送，改一下**

```bash
git commit --amend -m "改好的说明"
```

**提交错了，想撤销这一步（代码不丢，改动回到工作区）**

```bash
git reset --soft HEAD~1
```

**推送被拒（远端比本地新），先同步再推**

```bash
git -c http.proxy= -c https.proxy= fetch origin
git rebase origin/dev
git push origin dev
```

**看最近几次提交**

```bash
git log --oneline -5
```

**看某次提交改了哪些文件**

```bash
git show --stat <提交号>
```

---

**提交书写格式**

提交信息以**一行英文标题**开头，空一行后接英文、中文两部分正文：英文在前、中文在后，两部分之间用单独一行 `---` 分隔。

标题用祈使句英文概括本次提交，与中文部分的「提交总结」对应；不加 `feat:` 这类类型前缀，类型由正文的分节体现。

本格式适用于**所有分支**的提交：`dev`、`main`、`test`、`web`、`ide`、`ide-dev` 一律按此书写，没有例外。

**英文部分**

```markdown
Add the hitbox library and standardize the API documentation format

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

**书写要求**

- 首行是一行英文标题，空一行后再写 `# Commit Log`。
- 不使用 emoji，纯文字。
- 中文部分除专业术语、代码、文件名与路径外一律用中文；子标题只用「新增」「修复」这类中文，不写 `feat`、`fix`。
- 英文部分的子标题按类型表首字母大写：`Feat`、`Fix`、`Docs`……，不写全小写类型名。
- 子标题统一按下方类型表的顺序书写；某一类没有内容就整节省略，不留空标题。
- `修改数量` 的 `+` / `-` 填本次提交的增删行数（`git diff --cached --numstat` 汇总）。
- `主要文件` 用文件树列出本次改动的文件。

**子标题与类型对照**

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
