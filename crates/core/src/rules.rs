//! Declarative ruleset: schema, built-in Windows baselines, dynamic discovery,
//! registry and diff. A ruleset never contains executable code; tool discovery
//! goes through the allow-list in `probe.rs`.

use crate::config::Config;
use crate::error::{DevcleanError, Result};
use crate::model::{ChangeKind, Level, ProbeSpec, Rule, RuleChange, RulePackage};
use crate::platform::expand_pattern;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

pub const BUILTIN_VERSION: &str = "1.3.0";

#[allow(clippy::too_many_arguments)]
fn rule(
    id: &str,
    tool: &str,
    level: Level,
    command: &[&str],
    env_keys: &[&str],
    paths: &[&str],
    reason: &str,
    rebuild_hint: &str,
) -> Rule {
    Rule {
        id: id.into(),
        tool: tool.into(),
        level,
        probe: ProbeSpec {
            command: command.iter().map(|s| s.to_string()).collect(),
            env_keys: env_keys.iter().map(|s| s.to_string()).collect(),
            env_suffix: BTreeMap::new(),
        },
        paths: paths.iter().map(|s| s.to_string()).collect(),
        reason: reason.into(),
        rebuild_hint: rebuild_hint.into(),
        enabled: true,
        opt_in: false,
        builtin: true,
        protected: false,
    }
}

/// Declare that an environment variable points at a *parent* of the cache.
/// Without the suffix, e.g. CARGO_HOME would expose config.toml, credentials
/// and installed binaries as a cleanable directory.
fn with_env_suffix(mut r: Rule, key: &str, suffix: &str) -> Rule {
    r.probe.env_suffix.insert(key.into(), suffix.into());
    r
}

/// Image names checked before cleaning an application's cache. A running app
/// may hold file locks; the candidate is blocked instead of killing anything.
pub fn process_names(tool: &str) -> &'static [&'static str] {
    match tool {
        "VS Code" => &["Code.exe"],
        "VS Code Insiders" => &["Code - Insiders.exe"],
        "VSCodium" => &["VSCodium.exe"],
        "Cursor" => &["Cursor.exe"],
        "Windsurf" => &["Windsurf.exe"],
        "Trae" => &["Trae.exe"],
        "Claude" => &["Claude.exe"],
        "ChatGPT" => &["ChatGPT.exe"],
        "Visual Studio" => &["devenv.exe"],
        "Xcode" => &["Xcode"],
        "JetBrains" => &[
            "idea64.exe",
            "pycharm64.exe",
            "goland64.exe",
            "webstorm64.exe",
        ],
        _ => &[],
    }
}

const ELECTRON_CACHE_DIRS: [&str; 6] = [
    "Cache",
    "Code Cache",
    "GPUCache",
    "logs",
    "Crashpad",
    "CachedData",
];

/// Electron-based desktop clients. Only their rebuildable cache subdirectories
/// are L1; session and credential storage is protected by the global L3 list.
const ELECTRON_APPS: [(&str, &str, &str); 8] = [
    ("claude", "Claude", r"%APPDATA%\Claude"),
    ("chatgpt", "ChatGPT", r"%APPDATA%\ChatGPT"),
    ("gemini", "Gemini", r"%APPDATA%\Gemini"),
    ("windsurf", "Windsurf", r"%APPDATA%\Windsurf"),
    ("trae", "Trae", r"%APPDATA%\Trae"),
    ("opencode", "OpenCode", r"%LOCALAPPDATA%\OpenCode"),
    (
        "vscode-insiders",
        "VS Code Insiders",
        r"%APPDATA%\Code - Insiders",
    ),
    ("vscodium", "VSCodium", r"%APPDATA%\VSCodium"),
];

/// Platform-aware built-in ruleset. Selects native paths for Windows, macOS,
/// and Linux respectively.
pub fn builtin_rules() -> Vec<Rule> {
    #[cfg(target_os = "macos")]
    {
        macos_rules()
    }
    #[cfg(target_os = "linux")]
    {
        linux_rules()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        windows_rules()
    }
}

/// Windows baselines. Every path is a *fallback*: the probe layer always tries
/// the tool's own command and environment first. A path that does not exist
/// never produces a candidate.
pub fn windows_rules() -> Vec<Rule> {
    let mut rules =
        vec![
        rule(
            "npm.cache", "npm", Level::L1,
            &["npm"], &["npm_config_cache"],
            &[r"%LOCALAPPDATA%\npm-cache"],
            "npm 官方内容寻址缓存，损坏可自愈",
            "下次 npm install 会重新下载依赖，首次安装变慢；已装好的项目不受影响",
        ),
        with_env_suffix(
            rule(
                "pnpm.store", "pnpm", Level::L1,
                &["pnpm"], &[],
                &[r"%LOCALAPPDATA%\pnpm\store", r"%LOCALAPPDATA%\pnpm-store"],
                "pnpm 内容寻址存储，项目内多为硬链接",
                "已安装项目的硬链接会失效，需重新 pnpm install；不会删除项目源码",
            ),
            "PNPM_HOME", r"store",
        ),
        rule(
            "yarn.cache", "yarn", Level::L1,
            &["yarn"], &["YARN_CACHE_FOLDER"],
            &[r"%LOCALAPPDATA%\Yarn\Cache", r"%LOCALAPPDATA%\Yarn\Berry\cache"],
            "Yarn 全局包缓存",
            "下次 yarn install 需重新下载；已安装项目不受影响",
        ),
        with_env_suffix(
            rule(
                "bun.cache", "bun", Level::L1,
                &["bun"], &[],
                &[r"%USERPROFILE%\.bun\install\cache"],
                "Bun 全局安装缓存",
                "下次 bun install 需重新下载；项目源码不受影响",
            ),
            "BUN_INSTALL", r"install\cache",
        ),
        with_env_suffix(
            rule(
                "cargo.registry-cache", "cargo", Level::L1,
                &[], &[],
                &[r"%USERPROFILE%\.cargo\registry\cache"],
                "Cargo 下载的 crate 压缩包缓存",
                "下次 cargo build 会重新下载 crate 压缩包；不影响已编译产物",
            ),
            "CARGO_HOME", r"registry\cache",
        ),
        with_env_suffix(
            rule(
                "cargo.registry-src", "cargo", Level::L2,
                &[], &[],
                &[r"%USERPROFILE%\.cargo\registry\src"],
                "crate 解压源码，可按需重新解压",
                "下次构建需重新解压，磁盘会再次占用；正在开发的项目建议保留",
            ),
            "CARGO_HOME", r"registry\src",
        ),
        with_env_suffix(
            rule(
                "cargo.git-checkouts", "cargo", Level::L2,
                &[], &[],
                &[r"%USERPROFILE%\.cargo\git\checkouts"],
                "Cargo 从 git 依赖检出的源码副本",
                "下次构建会重新检出 git 依赖；离线构建会受影响",
            ),
            "CARGO_HOME", r"git\checkouts",
        ),
        with_env_suffix(
            rule(
                "cargo.git-db", "cargo", Level::L2,
                &[], &[],
                &[r"%USERPROFILE%\.cargo\git\db"],
                "Cargo 的 git 依赖本地裸仓库",
                "下次构建需重新 fetch git 依赖；离线构建会受影响",
            ),
            "CARGO_HOME", r"git\db",
        ),
        rule(
            "go.build-cache", "go", Level::L1,
            &["go-cache"], &["GOCACHE"],
            &[r"%LOCALAPPDATA%\go-build"],
            "Go 构建缓存",
            "之后首次 go build 会变慢并重新生成缓存；不影响代码",
        ),
        rule(
            "go.mod-cache", "go", Level::L2,
            &["go-mod"], &["GOMODCACHE"],
            &[r"%USERPROFILE%\go\pkg\mod"],
            "Go 模块下载缓存",
            "下次 go mod download 需重新拉取模块；离线构建会受影响，vendor 目录不受影响",
        ),
        rule(
            "pip.cache", "pip", Level::L1,
            &["pip"], &["PIP_CACHE_DIR"],
            &[r"%LOCALAPPDATA%\pip\Cache", r"%LOCALAPPDATA%\pip\cache"],
            "pip 的 HTTP 与 wheel 缓存",
            "下次 pip install 需重新下载 wheel；已安装环境不受影响",
        ),
        rule(
            "uv.cache", "uv", Level::L1,
            &["uv"], &["UV_CACHE_DIR"],
            &[r"%LOCALAPPDATA%\uv\cache"],
            "uv 的 Python 包缓存",
            "下次 uv sync 会重新下载；虚拟环境本身不受影响",
        ),
        rule(
            "poetry.cache", "poetry", Level::L1,
            &[], &["POETRY_CACHE_DIR"],
            &[r"%LOCALAPPDATA%\pypoetry\Cache"],
            "Poetry 包缓存",
            "下次 poetry install 需重新下载；项目虚拟环境不受影响",
        ),
        with_env_suffix(
            rule(
                "gradle.caches", "gradle", Level::L2,
                &[], &[],
                &[r"%USERPROFILE%\.gradle\caches"],
                "Gradle 依赖与构建缓存",
                "下次 Gradle 构建需重新下载依赖并全量编译，首次构建明显变慢",
            ),
            "GRADLE_USER_HOME", r"caches",
        ),
        with_env_suffix(
            rule(
                "gradle.wrapper", "gradle", Level::L2,
                &[], &[],
                &[r"%USERPROFILE%\.gradle\wrapper\dists"],
                "Gradle Wrapper 下载的发行版压缩包与解压目录",
                "下次执行 gradlew 需重新下载 Gradle 发行版，无网络时无法构建",
            ),
            "GRADLE_USER_HOME", r"wrapper\dists",
        ),
        rule(
            "maven.repository", "maven", Level::L2,
            &[], &[],
            &[r"%USERPROFILE%\.m2\repository"],
            "Maven 本地仓库（含自己 install 的构件）",
            "会一并删除本地 install 的快照包，下次构建需重新下载；建议仅在确认无需离线构建时清理",
        ),
        rule(
            "nuget.packages", "nuget", Level::L2,
            &[], &["NUGET_PACKAGES"],
            &[r"%USERPROFILE%\.nuget\packages"],
            "NuGet 全局包目录",
            "下次还原需重新下载；离线开发会受影响",
        ),
        rule(
            "deno.cache", "deno", Level::L1,
            &[], &["DENO_DIR"],
            &[r"%USERPROFILE%\.cache\deno", r"%LOCALAPPDATA%\deno"],
            "Deno 模块与编译缓存",
            "下次运行需重新下载模块；代码不受影响",
        ),
        rule(
            "composer.cache", "composer", Level::L1,
            &[], &["COMPOSER_CACHE_DIR"],
            &[r"%LOCALAPPDATA%\Composer\cache"],
            "Composer 包缓存",
            "下次 composer install 需重新下载",
        ),
        rule(
            "pub.cache", "dart", Level::L1,
            &[], &["PUB_CACHE"],
            &[r"%LOCALAPPDATA%\Pub\Cache"],
            "Dart/Flutter pub 缓存",
            "下次 pub get 需重新下载",
        ),
        rule(
            "npm.logs", "npm", Level::L1,
            &[], &[],
            &[r"%LOCALAPPDATA%\npm-cache\_logs", r"%USERPROFILE%\.npm\_logs"],
            "npm 运行日志，可随时重建",
            "仅删除调试日志，不影响 npm 包缓存与已安装项目",
        ),
        rule(
            "mcp.npx-cache", "MCP / npx", Level::L1,
            &[], &[],
            &[r"%LOCALAPPDATA%\npm-cache\_npx", r"%USERPROFILE%\.npm\_npx"],
            "npx 与 MCP Server 临时拉取的运行包缓存",
            "下次执行 npx 或启动基于 npx 的 MCP Server 会按需重新下载；配置不受影响",
        ),
        rule(
            "conda.pkgs", "Conda", Level::L2,
            &[], &["CONDA_PKGS_DIRS"],
            &[
                r"%USERPROFILE%\.conda\pkgs",
                r"%USERPROFILE%\miniconda3\pkgs",
                r"%USERPROFILE%\anaconda3\pkgs",
            ],
            "Conda / Mamba 下载的包归档与解压缓存（通常体积较大）",
            "已创建的环境不受影响；后续新建环境或离线安装需重新下载包",
        ),
        rule(
            "scoop.cache", "Scoop", Level::L1,
            &[], &[],
            &[r"%USERPROFILE%\scoop\cache"],
            "Scoop 安装器下载的压缩包缓存",
            "已安装的命令行工具不受影响；重新安装旧版本时需重新下载",
        ),
        rule(
            "winget.temp", "WinGet", Level::L1,
            &[], &[],
            &[r"%LOCALAPPDATA%\Temp\WinGet"],
            "WinGet 安装包临时目录",
            "仅清理历史安装残留，不影响已安装程序",
        ),
        rule(
            "windows.crashdumps", "CrashDumps", Level::L1,
            &[], &[],
            &[r"%LOCALAPPDATA%\CrashDumps"],
            "本地程序崩溃转储文件（.dmp）",
            "仅删除崩溃诊断转储，若无需排查近期崩溃可安全清理",
        ),
        // ---- AI Agent runtimes & local AI model caches -----------------
        rule(
            "claude-code.caches", "Claude Code", Level::L1,
            &[], &[],
            &[
                r"%USERPROFILE%\.claude\debug",
                r"%USERPROFILE%\.claude\shell-snapshots",
                r"%USERPROFILE%\.claude\statsig",
            ],
            "Claude Code 调试日志与临时 Shell 快照（不含会话、配置与 Skills）",
            "运行 Claude Code 时自动重建；会话历史、CLAUDE.md 与 skills 均受 L3 保护",
        ),
        rule(
            "codex.logs", "Codex CLI", Level::L1,
            &[], &[],
            &[
                r"%USERPROFILE%\.codex\log",
                r"%USERPROFILE%\.codex\tmp",
            ],
            "Codex CLI 运行日志与临时文件（不含认证与会话）",
            "重启 Codex CLI 自动重建；登录态、配置与会话均保留",
        ),
        rule(
            "gemini-cli.tmp", "Gemini CLI", Level::L1,
            &[], &[],
            &[r"%USERPROFILE%\.gemini\tmp"],
            "Gemini CLI 临时运行文件（不含 Skills 与 OAuth 凭据）",
            "下次运行自动重建；skills、配置与登录态均受 L3 保护",
        ),
        with_env_suffix(
            rule(
                "huggingface.hub", "Hugging Face", Level::L2,
                &[], &["HUGGINGFACE_HUB_CACHE"],
                &[r"%USERPROFILE%\.cache\huggingface\hub"],
                "Hugging Face Hub 本地模型与数据集权重缓存（常为数十 GB 大户）",
                "下次加载对应模型需重新从远端下载权重，耗时长且消耗流量；代码不受影响",
            ),
            "HF_HOME", "hub",
        ),
        rule(
            "modelscope.cache", "ModelScope", Level::L2,
            &[], &["MODELSCOPE_CACHE"],
            &[r"%USERPROFILE%\.cache\modelscope\hub"],
            "魔搭 ModelScope 本地模型权重缓存",
            "下次加载模型需重新下载权重；代码与配置不受影响",
        ),
        rule(
            "torch.cache", "PyTorch", Level::L2,
            &[], &["TORCH_HOME"],
            &[r"%USERPROFILE%\.cache\torch"],
            "PyTorch 预训练模型与 Hub 缓存",
            "下次加载预训练权重会重新下载；训练代码与本地 checkpoint 不受影响",
        ),
        rule(
            "triton.cache", "Triton / CUDA", Level::L1,
            &[], &["TRITON_CACHE_DIR"],
            &[
                r"%USERPROFILE%\.triton\cache",
                r"%LOCALAPPDATA%\NVIDIA\ComputeCache",
            ],
            "Triton 与 NVIDIA CUDA 内核编译缓存",
            "下次推理/训练首次编译内核会稍慢并自动重建；模型与代码不受影响",
        ),
        rule(
            "whisper.cache", "Whisper / Tiktoken", Level::L2,
            &[], &[],
            &[
                r"%USERPROFILE%\.cache\whisper",
                r"%USERPROFILE%\.cache\tiktoken",
            ],
            "Whisper 语音模型与 Tiktoken 分词词表缓存",
            "下次调用需重新下载模型或词表；业务代码不受影响",
        ),
        rule(
            "nuget.http-cache", "nuget", Level::L1,
            &[], &[],
            &[r"%LOCALAPPDATA%\NuGet\v3-cache", r"%LOCALAPPDATA%\NuGet\plugins-cache"],
            "NuGet HTTP 与插件缓存",
            "下次还原会重新请求索引；本地包目录与项目文件不受影响",
        ),
        rule(
            "playwright.browsers", "Playwright", Level::L2,
            &[], &["PLAYWRIGHT_BROWSERS_PATH"],
            &[r"%LOCALAPPDATA%\ms-playwright"],
            "Playwright 下载的浏览器二进制",
            "需重新执行 npx playwright install 下载浏览器，体积较大且耗时；测试代码不受影响",
        ),
        rule(
            "cypress.cache", "Cypress", Level::L2,
            &[], &[],
            &[r"%LOCALAPPDATA%\Cypress\Cache", r"%APPDATA%\Cypress\cy"],
            "Cypress 二进制与运行时缓存",
            "需重新执行 cypress install；测试用例与配置不受影响",
        ),
        rule(
            "electron.cache", "Electron", Level::L1,
            &[], &["ELECTRON_CACHE"],
            &[r"%APPDATA%\Electron\Cache", r"%LOCALAPPDATA%\electron\Cache"],
            "Electron 运行时下载缓存",
            "下次打包需重新下载 Electron 二进制；应用源码不受影响",
        ),
        rule(
            "node.corepack", "Corepack", Level::L1,
            &[], &[],
            &[r"%LOCALAPPDATA%\node\corepack", r"%USERPROFILE%\.cache\node\corepack"],
            "Corepack 下载的包管理器发行版缓存",
            "下次 corepack 启用包管理器时会重新下载；项目锁文件不受影响",
        ),
        rule(
            "vscode.caches", "VS Code", Level::L1,
            &[], &[],
            &[
                r"%APPDATA%\Code\Cache",
                r"%APPDATA%\Code\Code Cache",
                r"%APPDATA%\Code\GPUCache",
                r"%APPDATA%\Code\CachedData",
                r"%APPDATA%\Code\CachedExtensionVSIXs",
                r"%APPDATA%\Code\logs",
                r"%APPDATA%\Code\Crashpad",
            ],
            "Chromium/Electron 可重建缓存与会话日志",
            "重启编辑器后自动重建，首次启动稍慢；设置、插件、登录态均保留",
        ),
        rule(
            "vscode.workspace-storage", "VS Code", Level::L2,
            &[], &[],
            &[r"%APPDATA%\Code\User\workspaceStorage"],
            "每个曾打开过的项目的工作区状态（含已删除项目）",
            "会丢失各项目的任务历史与 UI 布局，重新打开项目时重建；设置与插件不受影响",
        ),
    ];

    // Electron-based AI clients and editor forks. Cache subdirectories only.
    for (id, tool, base) in ELECTRON_APPS {
        let paths: Vec<String> = ELECTRON_CACHE_DIRS
            .iter()
            .map(|sub| format!("{base}\\{sub}"))
            .collect();
        let path_refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        rules.push(rule(
            &format!("{id}.caches"),
            tool,
            Level::L1,
            &[],
            &[],
            &path_refs,
            "Electron 可重建缓存与日志，不含会话与凭据",
            "重启该客户端后自动重建，首次启动稍慢；会话记录、账号与配置保持不变",
        ));
    }

    let mut cursor = rule(
        "cursor.caches",
        "Cursor",
        Level::L1,
        &[],
        &[],
        &[
            r"%APPDATA%\Cursor\Cache",
            r"%APPDATA%\Cursor\Code Cache",
            r"%APPDATA%\Cursor\GPUCache",
            r"%APPDATA%\Cursor\logs",
            r"%APPDATA%\Cursor\Crashpad",
        ],
        "Cursor 的 Electron 可重建缓存",
        "重启 Cursor 后自动重建；聊天记录与账号配置保持不变",
    );
    cursor.opt_in = true;
    rules.push(cursor);

    // ---- Hard-protected L3 entries -------------------------------------
    let mut vscode_config = rule(
        "vscode.user-config",
        "VS Code",
        Level::L3,
        &[],
        &[],
        &[
            r"%APPDATA%\Code\User\settings.json",
            r"%APPDATA%\Code\User\keybindings.json",
            r"%APPDATA%\Code\User\snippets",
            r"%APPDATA%\Code\User\globalStorage",
        ],
        "用户配置、快捷键、片段与登录态所在位置，禁止清理",
        "此位置永不进入可清理列表",
    );
    vscode_config.protected = true;
    vscode_config.enabled = false;
    rules.push(vscode_config);

    let mut ai_sessions = rule(
        "ai.session-data",
        "AI clients",
        Level::L3,
        &[],
        &[],
        &[],
        "AI 客户端的会话历史、凭据与 Local Storage / IndexedDB 为硬保护项",
        "按目录组件名全局保护，不受规则包修改影响",
    );
    ai_sessions.protected = true;
    ai_sessions.enabled = false;
    rules.push(ai_sessions);

    let mut ai_agent_assets = rule(
        "ai.agent-assets",
        "AI Agents",
        Level::L3,
        &[],
        &[],
        &[],
        "AI Agent 的 Skills、CLAUDE.md / AGENTS.md、mcp.json、Memory 与会话记录为硬保护项",
        "按组件名代码级永久保护，永不进入可清理列表",
    );
    ai_agent_assets.protected = true;
    ai_agent_assets.enabled = false;
    rules.push(ai_agent_assets);

    rules
}

/// macOS baselines covering Apple developer stacks (Xcode, CoreSimulator,
/// Homebrew, CocoaPods, SwiftPM), common language caches, and AI Agents / local models.
pub fn macos_rules() -> Vec<Rule> {
    let mut rules = vec![
        rule(
            "xcode.derived-data",
            "Xcode",
            Level::L2,
            &[],
            &[],
            &["~/Library/Developer/Xcode/DerivedData"],
            "Xcode 编译中间产物与索引缓存（常为 10–50GB 大户）",
            "下次 Xcode 打开工程会重新编译与建索引；源码与签名证书不受影响",
        ),
        rule(
            "xcode.simulator-caches",
            "Xcode",
            Level::L1,
            &[],
            &[],
            &["~/Library/Developer/CoreSimulator/Caches"],
            "iOS 模拟器运行时与 DYLD 缓存",
            "下次启动模拟器自动重建；模拟器内应用数据不受影响",
        ),
        rule(
            "xcode.device-support",
            "Xcode",
            Level::L2,
            &[],
            &[],
            &["~/Library/Developer/Xcode/iOS DeviceSupport"],
            "历史真机调试符号文件（旧 iOS 版本不再连接时可清理）",
            "再次连接对应 iOS 版本真机时会自动重新提取符号；不影响项目代码",
        ),
        rule(
            "homebrew.cache",
            "Homebrew",
            Level::L1,
            &["brew"],
            &["HOMEBREW_CACHE"],
            &["~/Library/Caches/Homebrew"],
            "Homebrew 下载的源码包与 bottle 缓存",
            "已安装软件包不受影响；重新安装旧版本时需重新下载",
        ),
        rule(
            "cocoapods.cache",
            "CocoaPods",
            Level::L1,
            &[],
            &[],
            &["~/Library/Caches/CocoaPods"],
            "CocoaPods 本地 pod 缓存",
            "下次 pod install 需重新下载；已装好的工程不受影响",
        ),
        rule(
            "swiftpm.cache",
            "SwiftPM",
            Level::L1,
            &[],
            &[],
            &["~/Library/Caches/org.swift.swiftpm"],
            "Swift Package Manager 下载缓存",
            "下次 swift package resolve 需重新拉取依赖",
        ),
        rule(
            "npm.cache",
            "npm",
            Level::L1,
            &["npm"],
            &["npm_config_cache"],
            &["~/.npm/_cacache"],
            "npm 官方内容寻址缓存",
            "下次 npm install 会重新下载依赖；已装好的项目不受影响",
        ),
        rule(
            "mcp.npx-cache",
            "MCP / npx",
            Level::L1,
            &[],
            &[],
            &["~/.npm/_npx"],
            "npx 与 MCP Server 临时拉取的运行包缓存",
            "下次启动基于 npx 的 MCP Server 会按需重新下载；配置不受影响",
        ),
        with_env_suffix(
            rule(
                "pnpm.store",
                "pnpm",
                Level::L1,
                &["pnpm"],
                &[],
                &["~/Library/pnpm/store"],
                "pnpm 内容寻址存储",
                "已安装项目的硬链接会失效，需重新 pnpm install；不会删除项目源码",
            ),
            "PNPM_HOME",
            "store",
        ),
        rule(
            "yarn.cache",
            "yarn",
            Level::L1,
            &["yarn"],
            &["YARN_CACHE_FOLDER"],
            &["~/Library/Caches/Yarn"],
            "Yarn 全局包缓存",
            "下次 yarn install 需重新下载",
        ),
        with_env_suffix(
            rule(
                "bun.cache",
                "bun",
                Level::L1,
                &["bun"],
                &[],
                &["~/.bun/install/cache"],
                "Bun 全局安装缓存",
                "下次 bun install 需重新下载",
            ),
            "BUN_INSTALL",
            "install/cache",
        ),
        with_env_suffix(
            rule(
                "cargo.registry-cache",
                "cargo",
                Level::L1,
                &[],
                &[],
                &["~/.cargo/registry/cache"],
                "Cargo crate 压缩包缓存",
                "下次 cargo build 会重新下载 crate 压缩包",
            ),
            "CARGO_HOME",
            "registry/cache",
        ),
        rule(
            "go.build-cache",
            "go",
            Level::L1,
            &["go-cache"],
            &["GOCACHE"],
            &["~/Library/Caches/go-build"],
            "Go 构建缓存",
            "首次 go build 会重新生成缓存",
        ),
        rule(
            "pip.cache",
            "pip",
            Level::L1,
            &["pip"],
            &["PIP_CACHE_DIR"],
            &["~/Library/Caches/pip"],
            "pip HTTP 与 wheel 缓存",
            "下次 pip install 需重新下载 wheel",
        ),
        rule(
            "uv.cache",
            "uv",
            Level::L1,
            &["uv"],
            &["UV_CACHE_DIR"],
            &["~/Library/Caches/uv"],
            "uv Python 包缓存",
            "下次 uv sync 需重新下载；虚拟环境不受影响",
        ),
        rule(
            "conda.pkgs",
            "Conda",
            Level::L2,
            &[],
            &["CONDA_PKGS_DIRS"],
            &[
                "~/.conda/pkgs",
                "~/miniconda3/pkgs",
                "~/anaconda3/pkgs",
                "/opt/homebrew/Caskroom/miniconda/base/pkgs",
            ],
            "Conda / Mamba 包缓存",
            "已创建的环境不受影响；新建环境需重新下载包",
        ),
        rule(
            "claude-code.caches",
            "Claude Code",
            Level::L1,
            &[],
            &[],
            &[
                "~/.claude/debug",
                "~/.claude/shell-snapshots",
                "~/.claude/statsig",
            ],
            "Claude Code 调试日志与临时 Shell 快照（不含会话与 Skills）",
            "重启 Claude Code 自动重建；会话、CLAUDE.md 与 skills 受 L3 保护",
        ),
        rule(
            "codex.logs",
            "Codex CLI",
            Level::L1,
            &[],
            &[],
            &["~/.codex/log", "~/.codex/tmp"],
            "Codex CLI 运行日志与临时文件",
            "重启自动重建；登录态、配置与会话均保留",
        ),
        rule(
            "gemini-cli.tmp",
            "Gemini CLI",
            Level::L1,
            &[],
            &[],
            &["~/.gemini/tmp"],
            "Gemini CLI 临时运行文件",
            "下次运行自动重建；skills 与凭据受 L3 保护",
        ),
        with_env_suffix(
            rule(
                "huggingface.hub",
                "Hugging Face",
                Level::L2,
                &[],
                &["HUGGINGFACE_HUB_CACHE"],
                &["~/.cache/huggingface/hub"],
                "Hugging Face Hub 本地模型权重缓存",
                "下次加载对应模型需重新下载权重；代码不受影响",
            ),
            "HF_HOME",
            "hub",
        ),
        rule(
            "modelscope.cache",
            "ModelScope",
            Level::L2,
            &[],
            &["MODELSCOPE_CACHE"],
            &["~/.cache/modelscope/hub"],
            "魔搭 ModelScope 本地模型权重缓存",
            "下次加载模型需重新下载权重",
        ),
        rule(
            "torch.cache",
            "PyTorch",
            Level::L2,
            &[],
            &["TORCH_HOME"],
            &["~/.cache/torch"],
            "PyTorch 预训练模型与 Hub 缓存",
            "下次加载预训练权重会重新下载",
        ),
        rule(
            "whisper.cache",
            "Whisper / Tiktoken",
            Level::L2,
            &[],
            &[],
            &["~/.cache/whisper", "~/.cache/tiktoken"],
            "Whisper 语音模型与 Tiktoken 分词词表缓存",
            "下次调用需重新下载模型或词表",
        ),
    ];

    const MACOS_ELECTRON: [(&str, &str, &str); 6] = [
        ("vscode", "VS Code", "~/Library/Application Support/Code"),
        ("cursor", "Cursor", "~/Library/Application Support/Cursor"),
        ("claude", "Claude", "~/Library/Application Support/Claude"),
        (
            "chatgpt",
            "ChatGPT",
            "~/Library/Application Support/ChatGPT",
        ),
        (
            "windsurf",
            "Windsurf",
            "~/Library/Application Support/Windsurf",
        ),
        ("trae", "Trae", "~/Library/Application Support/Trae"),
    ];
    for (id, tool, base) in MACOS_ELECTRON {
        let paths: Vec<String> = ELECTRON_CACHE_DIRS
            .iter()
            .map(|sub| format!("{base}/{sub}"))
            .collect();
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        rules.push(rule(
            &format!("{id}.caches"),
            tool,
            Level::L1,
            &[],
            &[],
            &refs,
            "Electron 可重建缓存与日志，不含会话与凭据",
            "重启客户端后自动重建；会话记录、账号与配置保持不变",
        ));
    }

    let mut vscode_config = rule(
        "vscode.user-config",
        "VS Code",
        Level::L3,
        &[],
        &[],
        &[
            "~/Library/Application Support/Code/User/settings.json",
            "~/Library/Application Support/Code/User/keybindings.json",
            "~/Library/Application Support/Code/User/snippets",
            "~/Library/Application Support/Code/User/globalStorage",
        ],
        "用户配置、快捷键、片段与登录态所在位置，禁止清理",
        "此位置永不进入可清理列表",
    );
    vscode_config.protected = true;
    vscode_config.enabled = false;
    rules.push(vscode_config);

    let mut ai_sessions = rule(
        "ai.session-data",
        "AI clients",
        Level::L3,
        &[],
        &[],
        &[],
        "AI 客户端的会话历史、凭据与 Local Storage / IndexedDB 为硬保护项",
        "按目录组件名全局保护，不受规则包修改影响",
    );
    ai_sessions.protected = true;
    ai_sessions.enabled = false;
    rules.push(ai_sessions);

    let mut ai_agent_assets = rule(
        "ai.agent-assets",
        "AI Agents",
        Level::L3,
        &[],
        &[],
        &[],
        "AI Agent 的 Skills、CLAUDE.md / AGENTS.md、mcp.json、Memory 与会话记录为硬保护项",
        "按组件名代码级永久保护，永不进入可清理列表",
    );
    ai_agent_assets.protected = true;
    ai_agent_assets.enabled = false;
    rules.push(ai_agent_assets);

    rules
}

/// Native Linux ruleset (XDG ~/.cache, ~/.local/share, ~/.config) for cloud
/// devboxes, WSL interiors, and Linux desktops.
pub fn linux_rules() -> Vec<Rule> {
    let mut rules = vec![
        rule(
            "npm.cache",
            "npm",
            Level::L1,
            &["npm"],
            &["npm_config_cache"],
            &["~/.npm"],
            "npm 官方内容寻址缓存，损坏可自愈",
            "下次 npm install 会重新下载依赖；已安装项目不受影响",
        ),
        with_env_suffix(
            rule(
                "pnpm.store",
                "pnpm",
                Level::L1,
                &["pnpm"],
                &[],
                &["~/.local/share/pnpm/store", "~/.pnpm-store"],
                "pnpm 全局内容寻址仓库",
                "已安装项目的硬链接会失效，需重新 pnpm install",
            ),
            "PNPM_HOME",
            "store",
        ),
        rule(
            "yarn.cache",
            "yarn",
            Level::L1,
            &["yarn"],
            &["YARN_CACHE_FOLDER"],
            &["~/.cache/yarn"],
            "Yarn 全局包缓存",
            "下次 yarn install 需重新下载",
        ),
        with_env_suffix(
            rule(
                "bun.cache",
                "bun",
                Level::L1,
                &["bun"],
                &[],
                &["~/.bun/install/cache"],
                "Bun 全局安装缓存",
                "下次 bun install 需重新下载",
            ),
            "BUN_INSTALL",
            "install/cache",
        ),
        with_env_suffix(
            rule(
                "cargo.registry-cache",
                "cargo",
                Level::L1,
                &[],
                &[],
                &["~/.cargo/registry/cache"],
                "Cargo crate 压缩包缓存",
                "下次 cargo build 会重新下载 crate 压缩包",
            ),
            "CARGO_HOME",
            "registry/cache",
        ),
        rule(
            "go.build-cache",
            "go",
            Level::L1,
            &["go-cache"],
            &["GOCACHE"],
            &["~/.cache/go-build"],
            "Go 构建缓存",
            "首次 go build 会重新生成缓存",
        ),
        rule(
            "pip.cache",
            "pip",
            Level::L1,
            &["pip"],
            &["PIP_CACHE_DIR"],
            &["~/.cache/pip"],
            "pip HTTP 与 wheel 缓存",
            "下次 pip install 需重新下载 wheel",
        ),
        rule(
            "uv.cache",
            "uv",
            Level::L1,
            &["uv"],
            &["UV_CACHE_DIR"],
            &["~/.cache/uv"],
            "uv Python 包缓存",
            "下次 uv sync 需重新下载；虚拟环境不受影响",
        ),
        rule(
            "conda.pkgs",
            "Conda",
            Level::L2,
            &[],
            &["CONDA_PKGS_DIRS"],
            &["~/.conda/pkgs", "~/miniconda3/pkgs", "~/anaconda3/pkgs"],
            "Conda / Mamba 包缓存",
            "已创建的环境不受影响；新建环境需重新下载包",
        ),
        rule(
            "claude-code.caches",
            "Claude Code",
            Level::L1,
            &[],
            &[],
            &[
                "~/.claude/debug",
                "~/.claude/shell-snapshots",
                "~/.claude/statsig",
            ],
            "Claude Code 调试日志与临时 Shell 快照（不含会话与 Skills）",
            "重启 Claude Code 自动重建；会话、CLAUDE.md 与 skills 受 L3 保护",
        ),
        rule(
            "codex.logs",
            "Codex CLI",
            Level::L1,
            &[],
            &[],
            &["~/.codex/log", "~/.codex/tmp"],
            "Codex CLI 运行日志与临时文件",
            "重启自动重建；登录态、配置与会话均保留",
        ),
        rule(
            "gemini-cli.tmp",
            "Gemini CLI",
            Level::L1,
            &[],
            &[],
            &["~/.gemini/tmp"],
            "Gemini CLI 临时运行文件",
            "下次运行自动重建；skills 与凭据受 L3 保护",
        ),
        with_env_suffix(
            rule(
                "huggingface.hub",
                "Hugging Face",
                Level::L2,
                &[],
                &["HUGGINGFACE_HUB_CACHE"],
                &["~/.cache/huggingface/hub"],
                "Hugging Face Hub 本地模型权重缓存",
                "下次加载对应模型需重新下载权重；代码不受影响",
            ),
            "HF_HOME",
            "hub",
        ),
        rule(
            "modelscope.cache",
            "ModelScope",
            Level::L2,
            &[],
            &["MODELSCOPE_CACHE"],
            &["~/.cache/modelscope/hub"],
            "魔搭 ModelScope 本地模型权重缓存",
            "下次加载模型需重新下载权重",
        ),
        rule(
            "torch.cache",
            "PyTorch",
            Level::L2,
            &[],
            &["TORCH_HOME"],
            &["~/.cache/torch"],
            "PyTorch 预训练模型与 Hub 缓存",
            "下次加载预训练权重会重新下载",
        ),
    ];

    const LINUX_ELECTRON: [(&str, &str, &str); 4] = [
        ("vscode", "VS Code", "~/.config/Code"),
        ("cursor", "Cursor", "~/.config/Cursor"),
        ("windsurf", "Windsurf", "~/.config/Windsurf"),
        ("claude", "Claude", "~/.config/Claude"),
    ];
    for (id, tool, base) in LINUX_ELECTRON {
        let paths: Vec<String> = ELECTRON_CACHE_DIRS
            .iter()
            .map(|sub| format!("{base}/{sub}"))
            .collect();
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        rules.push(rule(
            &format!("{id}.caches"),
            tool,
            Level::L1,
            &[],
            &[],
            &refs,
            "Electron 可重建缓存与日志，不含会话与凭据",
            "重启客户端后自动重建；会话记录、账号与配置保持不变",
        ));
    }

    let mut vscode_config = rule(
        "vscode.user-config",
        "VS Code",
        Level::L3,
        &[],
        &[],
        &[
            "~/.config/Code/User/settings.json",
            "~/.config/Code/User/keybindings.json",
            "~/.config/Code/User/snippets",
            "~/.config/Code/User/globalStorage",
        ],
        "用户配置、快捷键、片段与登录态所在位置，禁止清理",
        "硬保护项，永不进入可清理列表",
    );
    vscode_config.protected = true;
    vscode_config.enabled = false;
    rules.push(vscode_config);

    let mut ai_agent_assets = rule(
        "ai.agent-assets",
        "AI Agents",
        Level::L3,
        &[],
        &[],
        &[],
        "AI Agent 的 Skills、CLAUDE.md / AGENTS.md、mcp.json、Memory 与会话记录为硬保护项",
        "按组件名代码级永久保护，永不进入可清理列表",
    );
    ai_agent_assets.protected = true;
    ai_agent_assets.enabled = false;
    rules.push(ai_agent_assets);

    rules
}

/// Directories whose layout depends on an installed version cannot be hard-coded.
/// Discover JetBrains / Visual Studio version folders at scan time and only
/// target their rebuildable subdirectories.
pub fn discover_extra_rules() -> Vec<Rule> {
    let mut out = Vec::new();
    let jetbrains_root = if cfg!(target_os = "macos") {
        expand_pattern("~/Library/Caches/JetBrains")
    } else if cfg!(target_os = "linux") {
        expand_pattern("~/.cache/JetBrains")
    } else {
        expand_pattern(r"%LOCALAPPDATA%\JetBrains")
    };
    if let Some(base) = jetbrains_root {
        if let Ok(entries) = fs::read_dir(&base) {
            for (index, entry) in entries.flatten().enumerate() {
                let version_dir = entry.path();
                if !version_dir.is_dir() {
                    continue;
                }
                let subdirs: Vec<String> = ["caches", "index", "tmp", "log"]
                    .iter()
                    .map(|s| version_dir.join(s).to_string_lossy().to_string())
                    .filter(|p| PathBuf::from(p).is_dir())
                    .collect();
                if subdirs.is_empty() {
                    continue;
                }
                let refs: Vec<&str> = subdirs.iter().map(String::as_str).collect();
                out.push(rule(
                    &format!("jetbrains.dynamic-{index}"),
                    "JetBrains",
                    Level::L2,
                    &[],
                    &[],
                    &refs,
                    "IDE 索引与临时文件，可重建",
                    "下次打开该 IDE 需重建索引，首次索引期间 CPU 占用较高；配置与项目不受影响",
                ));
            }
        }
    }
    if let Some(base) = expand_pattern(r"%LOCALAPPDATA%\Microsoft\VisualStudio") {
        if let Ok(entries) = fs::read_dir(&base) {
            for (index, entry) in entries.flatten().enumerate() {
                let version_dir = entry.path();
                if !version_dir.is_dir() {
                    continue;
                }
                let subdirs: Vec<String> = ["ComponentModelCache", "Designer", "Cache", "Temp"]
                    .iter()
                    .map(|s| version_dir.join(s).to_string_lossy().to_string())
                    .filter(|p| PathBuf::from(p).is_dir())
                    .collect();
                if subdirs.is_empty() {
                    continue;
                }
                let refs: Vec<&str> = subdirs.iter().map(String::as_str).collect();
                out.push(rule(
                    &format!("visualstudio.dynamic-{index}"),
                    "Visual Studio",
                    Level::L2,
                    &[],
                    &[],
                    &refs,
                    "Visual Studio 组件缓存与设计器临时文件",
                    "下次启动会重建缓存，首次加载稍慢；解决方案与用户设置不受影响",
                ));
            }
        }
    }

    // Discover AI model caches stored on non-system fixed drives (e.g. D:\huggingface\hub).
    // Deduplication in ScanService ensures a path already resolved via env vars is never listed twice.
    #[cfg(windows)]
    {
        const DRIVE_AI_CACHES: &[(&str, &str, &[&str], &str, &str)] = &[
            (
                "huggingface",
                "Hugging Face",
                &[
                    r"huggingface\hub",
                    r".cache\huggingface\hub",
                    r"hf_cache\hub",
                    r"AI\huggingface\hub",
                ],
                "其他磁盘上的 Hugging Face Hub 本地模型权重缓存",
                "下次加载对应模型需重新从远端下载权重；代码不受影响",
            ),
            (
                "modelscope",
                "ModelScope",
                &[
                    r"modelscope\hub",
                    r".cache\modelscope\hub",
                    r"AI\modelscope\hub",
                ],
                "其他磁盘上的魔搭 ModelScope 本地模型权重缓存",
                "下次加载模型需重新下载权重；代码与配置不受影响",
            ),
            (
                "torch",
                "PyTorch",
                &[r".cache\torch", r"AI\torch"],
                "其他磁盘上的 PyTorch 预训练模型与 Hub 缓存",
                "下次加载预训练权重会重新下载；训练代码与本地 checkpoint 不受影响",
            ),
        ];

        for drive in crate::migrate::list_drives() {
            if drive.is_system {
                continue;
            }
            let drive_root = PathBuf::from(&drive.root);
            let drive_tag = drive
                .letter
                .trim_end_matches(':')
                .to_ascii_lowercase();
            for (prefix, tool, rels, reason, hint) in DRIVE_AI_CACHES {
                let found: Vec<String> = rels
                    .iter()
                    .map(|rel| drive_root.join(rel))
                    .filter(|p| p.is_dir())
                    .map(|p| p.to_string_lossy().to_string())
                    .collect();
                if found.is_empty() {
                    continue;
                }
                let refs: Vec<&str> = found.iter().map(String::as_str).collect();
                out.push(rule(
                    &format!("{prefix}.drive-{drive_tag}"),
                    tool,
                    Level::L2,
                    &[],
                    &[],
                    &refs,
                    reason,
                    hint,
                ));
            }
        }
    }

    out
}

/// Directory components that must never be cleaned, regardless of what a
/// ruleset says. Checked case-insensitively on every candidate path.
pub fn is_protected_component(name: &str) -> bool {
    const PROTECTED: [&str; 30] = [
        "settings.json",
        "keybindings.json",
        "snippets",
        "globalstorage",
        "local storage",
        "indexeddb",
        "session storage",
        "credentials",
        "tokens",
        "conversations",
        "chats",
        "threads",
        "messages",
        "history",
        "state.vscdb",
        ".git",
        ".env",
        "secrets",
        "auth",
        "account",
        "login",
        ".devclean-quarantine",
        // AI Agent durable assets (skills, instructions, MCP config, memory, sessions)
        "skills",
        "claude.md",
        "agents.md",
        "mcp.json",
        "memory",
        "sessions",
        "oauth_creds.json",
        "auth.json",
    ];
    let lower = name.to_ascii_lowercase();
    PROTECTED.contains(&lower.as_str())
}

#[derive(Debug, Clone)]
pub struct RuleRegistry {
    pub package: RulePackage,
}

impl RuleRegistry {
    pub fn builtin() -> Self {
        Self {
            package: RulePackage {
                version: BUILTIN_VERSION.into(),
                rules: builtin_rules(),
                signature: None,
            },
        }
    }

    pub fn load(cfg: &Config) -> Result<Self> {
        let path = cfg.rules_dir().join("current.json");
        match fs::read_to_string(&path) {
            Ok(text) => {
                let package: RulePackage = serde_json::from_str(&text)?;
                if package.rules.is_empty() {
                    return Err(DevcleanError::Ruleset("local ruleset is empty".into()));
                }
                Ok(Self { package })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::builtin()),
            Err(_) => Ok(Self::builtin()),
        }
    }

    pub fn save(&self, cfg: &Config) -> Result<()> {
        fs::create_dir_all(cfg.rules_dir())?;
        let path = cfg.rules_dir().join("current.json");
        let text = serde_json::to_string_pretty(&self.package)?;
        fs::write(path, text)?;
        Ok(())
    }

    pub fn version(&self) -> &str {
        &self.package.version
    }

    /// Rules that participate in a scan, plus dynamically discovered ones.
    pub fn active_rules(&self) -> Vec<Rule> {
        let mut rules: Vec<Rule> = self
            .package
            .rules
            .iter()
            .filter(|r| r.enabled && !r.paths.is_empty())
            .cloned()
            .collect();
        let known: BTreeSet<String> = rules.iter().map(|r| r.id.clone()).collect();
        for extra in discover_extra_rules() {
            if !known.contains(&extra.id) {
                rules.push(extra);
            }
        }
        rules
    }

    pub fn protected_prefixes(&self) -> Vec<PathBuf> {
        self.package
            .rules
            .iter()
            .filter(|r| r.protected && r.level == Level::L3)
            .flat_map(|r| r.paths.iter().filter_map(|p| expand_pattern(p)))
            .collect()
    }

    pub fn apply_update(
        &mut self,
        incoming: RulePackage,
        confirmed_ids: &[String],
    ) -> Result<Vec<RuleChange>> {
        let changes = diff(&self.package, &incoming);
        let confirmed: BTreeSet<&str> = confirmed_ids.iter().map(String::as_str).collect();

        let old_protected: BTreeMap<&str, &Rule> = self
            .package
            .rules
            .iter()
            .filter(|r| r.protected)
            .map(|r| (r.id.as_str(), r))
            .collect();

        for (id, old) in &old_protected {
            match incoming.rules.iter().find(|r| r.id == *id) {
                None => {
                    return Err(DevcleanError::Ruleset(format!(
                        "protected rule {id} cannot be removed"
                    )))
                }
                Some(new) if new.level != old.level || new.paths != old.paths => {
                    return Err(DevcleanError::Ruleset(format!(
                        "protected rule {id} cannot be weakened"
                    )))
                }
                _ => {}
            }
        }

        for change in &changes {
            if change.needs_confirmation && !confirmed.contains(change.rule_id.as_str()) {
                return Err(DevcleanError::Ruleset(format!(
                    "escalation for {} requires explicit user confirmation",
                    change.rule_id
                )));
            }
        }

        self.package = incoming;
        Ok(changes)
    }
}

pub fn diff(old: &RulePackage, new: &RulePackage) -> Vec<RuleChange> {
    let old_map: BTreeMap<&str, &Rule> = old.rules.iter().map(|r| (r.id.as_str(), r)).collect();
    let new_map: BTreeMap<&str, &Rule> = new.rules.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut out = Vec::new();

    for (id, new_rule) in &new_map {
        match old_map.get(id) {
            None => out.push(RuleChange {
                rule_id: (*id).into(),
                kind: ChangeKind::Added,
                from_level: None,
                to_level: Some(new_rule.level),
                needs_confirmation: Level::is_escalation(None, Some(new_rule.level)),
            }),
            Some(old_rule) => {
                if old_rule.level != new_rule.level {
                    let escalation =
                        Level::is_escalation(Some(old_rule.level), Some(new_rule.level));
                    out.push(RuleChange {
                        rule_id: (*id).into(),
                        kind: if escalation {
                            ChangeKind::Escalated
                        } else {
                            ChangeKind::Modified
                        },
                        from_level: Some(old_rule.level),
                        to_level: Some(new_rule.level),
                        needs_confirmation: escalation,
                    });
                } else if serde_json::to_string(old_rule).ok()
                    != serde_json::to_string(new_rule).ok()
                {
                    out.push(RuleChange {
                        rule_id: (*id).into(),
                        kind: ChangeKind::Modified,
                        from_level: Some(old_rule.level),
                        to_level: Some(new_rule.level),
                        needs_confirmation: false,
                    });
                }
            }
        }
    }
    for id in old_map.keys() {
        if !new_map.contains_key(id) {
            out.push(RuleChange {
                rule_id: (*id).into(),
                kind: ChangeKind::Removed,
                from_level: old_map.get(id).map(|r| r.level),
                to_level: None,
                needs_confirmation: false,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_components_are_case_insensitive() {
        assert!(is_protected_component("Local Storage"));
        assert!(is_protected_component("SETTINGS.JSON"));
        assert!(is_protected_component("CLAUDE.md"));
        assert!(is_protected_component("SKILLS"));
        assert!(is_protected_component(".devclean-quarantine"));
        assert!(!is_protected_component("Cache"));
    }

    #[test]
    fn builtin_ruleset_is_substantially_expanded() {
        let win = windows_rules();
        assert!(win.len() >= 45);
        assert!(win.iter().any(|r| r.tool == "Claude"));
        assert!(win.iter().any(|r| r.id == "claude-code.caches"));
        assert!(win.iter().any(|r| r.id == "huggingface.hub"));
        assert!(win.iter().any(|r| r.id == "ai.agent-assets" && r.protected));
        assert!(win.iter().any(|r| r.level == Level::L3 && r.protected));

        let mac = macos_rules();
        assert!(mac.len() >= 30);
        assert!(mac.iter().any(|r| r.id == "xcode.derived-data"));
        assert!(mac.iter().any(|r| r.id == "homebrew.cache"));
        assert!(mac.iter().any(|r| r.id == "claude-code.caches"));
        assert!(mac.iter().any(|r| r.id == "ai.agent-assets" && r.protected));

        let lin = linux_rules();
        assert!(lin.len() >= 18);
        assert!(lin.iter().any(|r| r.id == "claude-code.caches"));
        assert!(lin.iter().any(|r| r.id == "ai.agent-assets" && r.protected));
    }

    #[test]
    fn parent_directory_env_vars_are_never_used_as_is() {
        // CARGO_HOME / PNPM_HOME / GRADLE_USER_HOME point at a parent tree that
        // contains config, credentials and binaries. They must only ever be
        // used with a suffix that narrows down to the cache subdirectory.
        for id in [
            "cargo.registry-cache",
            "cargo.registry-src",
            "pnpm.store",
            "gradle.caches",
        ] {
            let r = windows_rules().into_iter().find(|r| r.id == id).unwrap();
            assert!(!r.probe.env_suffix.is_empty(), "{id} must declare a suffix");
            assert!(
                !r.probe
                    .env_keys
                    .iter()
                    .any(|k| k.contains("HOME") || k == "PNPM_HOME"),
                "{id} must not treat a home variable as the cache itself"
            );
        }
        for r in builtin_rules() {
            assert!(
                !r.probe
                    .env_keys
                    .iter()
                    .any(|k| k == "CARGO_HOME" || k == "PNPM_HOME" || k == "GRADLE_USER_HOME"),
                "{} must not treat a home variable as the cache itself",
                r.id
            );
        }
    }

    #[test]
    fn diff_flags_escalation() {
        let mut old = RulePackage {
            version: "1.0.0".into(),
            rules: builtin_rules(),
            signature: None,
        };
        let mut new = old.clone();
        new.rules
            .iter_mut()
            .find(|r| r.id == "npm.cache")
            .unwrap()
            .level = Level::L3;
        assert!(diff(&old, &new)
            .iter()
            .any(|c| c.kind == ChangeKind::Modified));

        old.rules
            .iter_mut()
            .find(|r| r.id == "npm.cache")
            .unwrap()
            .level = Level::L3;
        new.rules
            .iter_mut()
            .find(|r| r.id == "npm.cache")
            .unwrap()
            .level = Level::L1;
        assert!(diff(&old, &new)
            .iter()
            .any(|c| c.kind == ChangeKind::Escalated && c.needs_confirmation));
    }

    #[test]
    fn protected_rules_cannot_be_weakened() {
        let mut registry = RuleRegistry::builtin();
        let mut incoming = registry.package.clone();
        incoming
            .rules
            .iter_mut()
            .find(|r| r.id == "vscode.user-config")
            .unwrap()
            .level = Level::L1;
        assert!(registry.apply_update(incoming, &[]).is_err());
    }

    #[test]
    fn all_three_os_rulesets_are_valid_and_keep_l3_protections() {
        for (name, rules) in [
            ("windows", windows_rules()),
            ("macos", macos_rules()),
            ("linux", linux_rules()),
        ] {
            assert!(rules.len() >= 18, "{name} ruleset too small");
            assert!(
                rules
                    .iter()
                    .any(|r| r.id == "ai.agent-assets" && r.protected && r.level == Level::L3),
                "{name} missing L3 ai.agent-assets"
            );
            assert!(
                rules
                    .iter()
                    .any(|r| r.id == "vscode.user-config" && r.protected && r.level == Level::L3),
                "{name} missing L3 vscode.user-config"
            );
            assert!(
                rules.iter().any(|r| r.id == "huggingface.hub"),
                "{name} missing huggingface.hub"
            );
        }
    }
}
