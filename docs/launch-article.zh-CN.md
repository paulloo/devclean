# C 盘只剩 3 个 G，我却一个文件都不敢删，于是写了个工具

上个月 C 盘又红了。

我按文件夹大小排了一遍，前几名是这些：

```
.cache\huggingface        41 GB
.ollama\models            33 GB
AppData\Local\pnpm        18 GB
.cargo + .rustup          14 GB
.gradle                   11 GB
.claude / .cursor / .codex  加起来 9 GB
```

【这里换成你自己的真实截图】

没有一样是垃圾，可我也没法放着不管。

模型是前两天刚拉的，删了要重新下几十个 G。pnpm 的 store 删了，下次装依赖又要等半天。`.cursor` 和 `.claude` 里面混着日志、缓存、聊天记录和配置，我分不清哪个文件夹是哪个。之前用某清理软件"一键加速"过一次，Cursor 的历史会话全没了。

所以每次 C 盘红了，我的处理方式都一样：删点微信缓存，清一下回收站，撑两周，再红。

## 我试过的几种办法

**手动 mklink 把目录挪到 D 盘。** 这个思路是对的，但我搬 Ollama 模型的时候 Ollama 还在后台跑，复制到一半报文件占用。我手动删了原目录再建联接，结果少了一个文件，模型加载直接报错。前后折腾了一个晚上。

**删 pnpm store。** 资源管理器显示 18 GB，删完 C 盘只多了 4 GB 左右。后来才知道 pnpm 用的是硬链接，同一份文件在 store 和项目的 node_modules 里各算一次大小，实际只占一份空间。

**用 WizTree 这类工具看占用。** 看得很清楚，但它只告诉你哪个文件夹大，不告诉你这个文件夹删了会怎样。`~/.claude/file-history` 能删吗？`state.vscdb` 是什么？还得一个个去搜。

**问 AI。** Claude 会建议你 `rm -rf ~/.cache`。它说得没错，那确实是缓存，但它不知道里面有你 40 GB 的模型。

## 所以我做了 DevClean

DevClean 是一个开源的磁盘清理工具，只管开发者电脑上的东西。下面按上面那几个坑，一个个说它怎么处理。

### 大文件夹不删，挪走

模型和包缓存这种东西，正确做法是挪到别的盘，原位置留一个联接，让工具链以为它还在老地方。

DevClean 预置了 17 类目录的搬家规则，包括 HuggingFace、Ollama、ModelScope、LM Studio、PyTorch、pnpm、Cargo、Rustup、uv、Gradle、Maven、NuGet、Go mod、Conda、Android SDK、Xcode DerivedData，还有 VS Code 和 Cursor 的工作区存储。选好目录和目标盘就行。

我自己手动搬的时候踩过的坑，它都处理了：

- 搬之前检查相关程序有没有在运行。Ollama 或 Cursor 开着的话，它会停下来告诉你是哪个进程，让你自己关掉。它不会帮你强杀进程。
- 先完整复制到目标盘，原目录一个字节都不动。复制失败就清掉目标盘上复制了一半的文件，当作什么都没发生。
- 复制成功后，原目录先改名留作备份，再建立联接，然后检查联接能不能正常打开。任何一步出错，都会自动换回原目录。全部通过后才删除备份。
- 搬到一半断电或者程序崩溃，下次启动会检测出来，帮你恢复到搬家之前的状态。
- Windows 上用目录联接（Junction），不需要管理员权限，不会弹 UAC。macOS 和 Linux 用符号链接。
- 每次搬家都留一份带 SHA-256 校验的记录。哪天不想用了，一条命令搬回原位。记录被改过的话，DevClean 会拒绝回迁。

```bash
devclean migrate list                  # 看哪些目录能搬、各占多少
devclean migrate run hf_cache --to D:  # 把 HuggingFace 缓存搬到 D 盘
devclean migrate rollback <id>         # 搬回去
```

### 能删的删，删了也能找回来

AI 工具这两年在用户目录里堆了大量日志和临时文件。比如 Claude Code 的 `debug` 和 `shell-snapshots`，Cursor 和 Windsurf 的 `GPUCache`、`Crashpad`，HuggingFace 下载中断留下的 `.incomplete` 文件。这些都可以删，只是平时没人告诉你。

DevClean 把扫出来的东西分成三级：

- L1 是纯缓存和日志，删了程序下次启动会自己重建。
- L2 删了会丢东西，比如 Playwright 的历史截图和 trace 文件。DevClean 会写清楚丢的是什么，你自己决定。
- L3 不允许删。包括 `.git`、`.env`、IDE 配置、`state.vscdb`、AI 聊天记录、`skills/`、`CLAUDE.md`、`AGENTS.md`、`mcp.json` 和各种凭据。这份名单写死在 Rust 代码里，规则文件改不了它，我自己发的远程规则更新也改不了。

点清理以后，文件也不会马上删掉。DevClean 先把它们移到同一块盘上的隔离目录，同盘移动只改目录项，几百 MB 也是一瞬间。发现删错了，整批恢复。确认没问题以后，你手动输入 `PURGE`，空间才真正释放。

我这么做的原因很简单：Cursor 聊天记录那次之后，我不想再遇到"点了一下，东西没了，也找不回来"。

### 告诉你实际能腾出多少

pnpm 这种硬链接的情况，DevClean 按文件的实际身份去重计算。界面上同时显示两个数字：看起来占了多少，删掉实际能回来多少。旁边会注明删了之后的代价，比如"下次 `pnpm install` 需要重新下载"。

### 其他几个我自己天天在用的功能

- WSL2 的虚拟磁盘文件只增不减，Docker 镜像也会越积越多。DevClean 会扫出它们各占多大，再给出官方的压缩和清理命令。它不会替你执行，这两样东西出问题代价太大。
- 用 Claude Code 或 Codex 并行开分支，经常留下一堆没清理的 Git worktree。`devclean projects --worktrees-only` 能列出来。
- 可以开托盘常驻，C 盘剩余空间低于你设的值时提醒一下。它只提醒，不会自己删任何东西。

### 让 AI 帮你看，但不给它删除权限

DevClean 带一个 MCP Server，接进 Claude Code、Cursor、Codex 或 Antigravity 以后，可以直接在对话里问"我 C 盘被什么占满了"。

```json
{
  "mcpServers": {
    "devclean": { "command": "devclean", "args": ["mcp"] }
  }
}
```

它提供 5 个工具，全部只读。Agent 能看到每个目录多大、属于哪一级、删了有什么代价，但它调不了删除和搬家。真要动手，还是你自己在桌面端点确认。我能接受 Agent 判断错，不能接受它判断错了还顺手把东西删了。

## 隐私

扫描全部在本机完成。文件路径、项目名、文件内容都不会上传。规则更新需要 Ed25519 签名验证，没有签名的规则包加载不了。代码是 MIT 协议，可以自己去看。

## 下载

GitHub：https://github.com/paulloo/devclean

安装包在 Releases 页面，Windows 有 `.msi` 和 `.exe`，macOS 是 `.dmg`，Linux 是 `.AppImage`，另外有单独的命令行版本。

上面说的功能全部免费。另外有一个 29 美元买断的 Pro 版，多了重复模型文件检测、自定义目录搬家和三台设备授权，不买完全不影响使用。

## 想请你帮几个忙

现在是 0.1 版本，我一个人能测的环境有限，很需要大家的反馈：

1. 你 C 盘上最大、又最不敢动的是哪个文件夹？如果 DevClean 还没覆盖，告诉我路径，我加进去。
2. 用的过程中哪一步让你犹豫了，或者看不懂提示？
3. 遇到 bug 请贴系统版本和目标盘的文件系统。我最没把握的是目标盘是 exFAT 的外接硬盘，还有 macOS 上的权限弹窗。
4. 用 MCP 的朋友，你希望 Agent 还能多看到什么？

GitHub Issues 和这个帖子下面的回复我都会看。用得顺手的话，点个 Star 我会很开心。
