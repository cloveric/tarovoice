# 清语 · QingYu for Windows（TaroVoice）

> **100% 纯 Rust + `egui` / `eframe`（`wgpu`）** 实现的 Windows 桌面版，对齐主仓库 `v0.10.2`（macOS 版）的全部核心功能、轻量 AI 后端润色与界面设计——**零 Node.js、零 Electron、零 WebView2**。

## 为什么选纯 Rust + `egui`

- **单一原生可执行文件**：无需打包 Chromium / WebView2 运行时，启动快、常驻内存占用低。
- **跨平台数据互通**：与 macOS 版共用 `v0.10.2` JSON 配置格式（`settings.json`、`lexicon.json`、`associations.json`、`history.json`、`learned.json`），以及同一份图标资源、11 个 AI 润色预设与 1473 条 `en` / `ja` 本地化词条。
- **本机优先 + 按需 AI 润色**：默认本机离线识别与规则整理，可按需一键开启轻量 AI 后端润色（3 档整理程度 + 7 种可选语气风格（含心理咨询） + 3 档标点风格），隐私应用强制退回本机。

在「识别与润色 → 本机识别」选择 X-ASR 后可开启「在输入框实时预览」。默认关闭。直接上屏模式下会将草稿写入支持的输入框，定稿原位替换。输入框不支持时仍在结束后上屏。旧版服务更新 [X-ASR 脚本](../docs/LOCAL_ASR.md#x-asr) 并重启后即可预览，无需重新下载模型。

## 功能对齐清单（对照 macOS `v0.10.2`）

| 能力模块 | Windows 实现 |
| --- | --- |
| 桌面 UI 与浮窗 | `egui` / `eframe 0.31.1`（`wgpu`），独立「主题」页（八种颜色的珠 × 浅/深色/跟随系统，说话时显示一颗大珠或一条里有颗珠）。珠用 WGSL 着色器实时画，没人用时停下；显卡不支持时换成静态图、3 步首次引导、9 个主窗口页面、7 状态浮窗与 4 抽屉、桌面浮标与托盘速控面板 |
| 系统托盘与单实例 | 原生 Win32 `Shell_NotifyIconW`（支持 Explorer 重启 `TaskbarCreated` 自动恢复）、左键弹出速控面板、右键快捷菜单、`CreateMutexW` 单实例唤醒 |
| 非抢焦点浮窗 | `WS_EX_NOACTIVATE \| WS_EX_TOOLWINDOW \| WS_EX_TOPMOST` + `WM_MOUSEACTIVATE` 子类化；进入候选编辑态时自动允许聚焦 |
| 全局快捷键 | `WH_KEYBOARD_LL`（忽略 `LLKHF_INJECTED` 与自身注入标记），按 Esc 取消听写，取消按键可自定义。支持 `右 Alt（长按）`、`右 Ctrl × 2`、`Alt + Space`、`Ctrl + Shift + Space`，也能录制单独的左右修饰键、功能键或组合键，选择按住说话或按键切换。翻译和风格可以各录各的键，说完直接上屏译文或对应的风格，在「更多快捷键」里还能继续添加 |
| 录音与电平 | `cpal`（WASAPI）+ `hound` 实时下混并重采样为 16 kHz 单声道 16-bit PCM WAV，24 柱电平表，重采样前先滤除高频，减少混叠杂音。`< 250 ms` 自动丢弃，识别失败暂存音频供重试。设备断开、锁屏或睡眠时保留已录部分，异常退出后可在主窗口重试（隐私应用除外） |
| 焦点保护与上屏 | 从托盘或浮窗开始时保留原输入窗口。`GetForegroundWindow` + UIPI 提权窗口检测 + `IUIAutomation` 密码框/光标/RuntimeId 探测（上屏本身不读取正文；自动学词会在上屏后短时间读取这个输入框，[范围和边界](../SECURITY.md)；X-ASR 实时输入会核对草稿，[旧版编辑框的读取范围](../SECURITY.md#x-asr-实时输入)）+ 剪贴板序列号校验后恢复文字、图片、文件等常见格式（普通应用 450 ms，常用终端 1.5 秒），临时文字不进入 Win+V 历史和云剪贴板+ `SendInput` 发送所选粘贴键 / 光标校验后 `Ctrl+Z` 撤销 |
| 密钥安全 | Windows 凭据管理器（`CredReadW` / `CredWriteW` / `CredDeleteW`，目标名 `QingYuIME:{provider}:{primary\|secondary}`）、仅本次生效（内存）或环境变量三种模式；绝不写入 JSON |
| 语音识别引擎 | 本机千问 `Qwen3-ASR 0.6B`（`8412` 共用 / `18412` 常驻）、SenseVoice（`18413`，可复制安装提示词）、[Paraformer](../docs/LOCAL_ASR.md#paraformer)（`18415`，省内存，建议搭配 AI 润色）、[X-ASR](../docs/LOCAL_ASR.md#x-asr)（18414，中英流式，暂不支持日语）+ 8 个在线/兼容引擎（阿里千问、火山豆包、Google Gemini、Google Cloud STT、OpenAI、Groq、Deepgram、自定义 OpenAI 兼容） |
| AI 后端润色 | 默认关闭；模型列表与配置左右分栏，内置 11 个低延迟预设（DeepSeek / 通义千问 / 豆包 / Gemini Flash-Lite / OpenAI / Groq / 本机 Ollama / LM Studio / llama.cpp / MLX / 自定义），支持 3 档整理程度（轻度保真 / 自然润色 / 精炼总结）、7 种可选语气风格（含心理咨询）、整段改口与英文专词合并、全部/字数/时长触发、迟到应用与质量校验 |
| 整理与词库 | 59 条内置词库 + 29 条联想短语、3 档标点风格（标准 / 空格断句 / 极简留空，可选仅聊天生效）、按「场景 / 排版 / 口语整理」分组并标明对 AI 润色是否有效、保护盾（引号/代码/URL/邮箱/路径/IP/`snake_case`/人名/数字/否定词）、原文 Diff 逐项撤销与一键恢复。自动学词和 Mac 版共用规则与测试用例：在输入框里改过的词自动记住，读音很像的词直接改对，拿不准的在「行为联想及词库」页问一声，两个开关默认打开 |
| 多语言与更新 | 自动从 `Sources/QingYuApp/Resources/{en,ja}.lproj/Localizable.strings` 同步简体中文 / English / 日本語，并叠加 Windows 术语；GitHub Releases 自动检查更新，安装版支持应用内 SHA-256 校验与一键静默升级 |

## 会员与同步

和 macOS 版是同一套规则，服务器端的约定见 `eval/sync_vectors.json`（各端逐字节一致）。不登录时不连接服务器。

- **登录**：在默认浏览器里用 Apple 或 Google 登录（OAuth + PKCE）。清语只在登录期间监听 `127.0.0.1` 的一个临时端口，收到答复、取消或满 5 分钟就关闭。
- **密钥**：登录就行，不用输码。同一个账号里已经有密钥的设备会自动把它加密交过来，那台设备要在线；都不在身边时可以输入恢复码。
- **保存在哪里**：登录信息和密钥一起存在 Windows 凭据管理器，目标名 `QingYuIME:member`。同步进度在数据目录的 `sync.json`，里面没有词。
- **剪贴板**：默认关闭。标为保密或不进剪贴板历史的内容、隐私应用里复制的内容，以及听写自己写进剪贴板的文字都不传。收到的文字不进云剪贴板。
- **测试**：`QINGYU_CLOUD_URL` 可以换成别的服务器。设了 `QINGYU_CLOUD_TEST` 才跑连真服务器的测试。

## 目录结构

```text
windows/
├── Cargo.toml                  # Rust workspace（4 个 crate）
├── assets/
│   ├── i18n/{en,ja}.json       # 由 scripts/sync-assets.py 同步生成
│   ├── icons/                  # qingyu.ico / icon-256.png / tray-32.png / Apple 与 Google 标志
│   └── qingyu_local_win.py     # 可选的本机 Qwen3-ASR 常驻推理脚本（127.0.0.1:18412）
├── crates/
│   ├── qingyu-core/            # 纯 Rust 核心：模型、整理、词库、差分、9 个 ASR 客户端、流水线、i18n
│   ├── qingyu-platform/        # Win32 适配层：凭据、快捷键、录音、焦点/上屏、浮窗样式、托盘、本地服务
│   ├── qingyu-cli/             # 命令行工具（providers / health / format / transcribe / conflicts / stop-local-service）
│   └── qingyu-app/             # 纯 Rust egui 桌面应用（QingYu.exe）
├── vendor/wgpu-hal/            # 打了小补丁的 wgpu-hal，让浮窗可以透明，见 vendor/README.md
└── scripts/
    ├── sync-assets.py          # 同步并校验 i18n 与 Windows 图标（--check 供 CI 使用）
    ├── build-windows.ps1       # 一键测试、Release 编译、便携 ZIP、NSIS 安装包与 SHA-256
    └── installer.nsi           # 每用户 NSIS 安装脚本（默认 %LOCALAPPDATA%\QingYuIME）
```

## 与 macOS 版的已知差异

- **快捷键显示与映射**：JSON 内部保留与 macOS 兼容的键名（`rightOptionHold` / `rightControlDoubleTap` / `optionSpace` / `controlShiftSpace`），Windows 界面显示为 `右 Alt（长按）` / `右 Ctrl × 2` / `Alt + Space` / `Ctrl + Shift + Space`，确认上屏为 `Ctrl+Enter`。
- **远程终端**　先在终端里试一下用哪组键能粘贴。在「快捷键与翻译 → 终端与远程桌面粘贴快捷键」选同一组。默认 Ctrl+V，也支持 Ctrl+Shift+V 和 Shift+Insert。清语按本机前台进程匹配 Windows Terminal、PuTTY、Xshell、MobaXterm、远程桌面等客户端。浏览器中的网页终端和编辑器内嵌终端仍用 Ctrl+V。
- **未看到文字时**　从桌面浮标的快捷面板或「历史记录」复制本次听写，再使用客户端的粘贴功能。想每次说完都看到「已请求粘贴」和复制图标，可在「快捷键与翻译 → 上屏与取消」打开提示，它只表示快捷键已发出。清语不会追加 Enter 或 Shift+Enter。
- **浮窗透明**　默认用 DX12 绘制，浮窗和 Mac 一样直接浮在桌面上。系统不支持，或者用 `--renderer` 换成 `wgpu-auto`、`glow-opaque` 时，浮窗下面会垫一张圆角卡片。
- **提权窗口（UIPI）**：普通权限运行的清语无法向“以管理员身份运行”的目标窗口自动发送 `Ctrl+V`。检测到该情况时会自动复制文本并提示手动粘贴，不会静默失败。
- **本机千问推理后端**：macOS 使用 `mlx-qwen3-asr`；Windows 使用 `qingyu_local_win.py`（优先 `qwen-asr`，自动选择 CUDA 或 CPU，其次 `transformers`；保持 `127.0.0.1:18412` 与 `8412` 共用退让协议一致）。
- **数据目录**：默认位于 `%APPDATA%\QingYuIME`（可通过 `QINGYU_DATA_DIR` 覆盖）；本机模型与 `agent.pid` 默认位于 `%LOCALAPPDATA%\QingYuIME\LocalASR`。

## 在 Windows 上构建与打包

前置条件：Rust stable（`x86_64-pc-windows-msvc`）、Python 3.9+；如需生成安装程序 `.exe`，另需 NSIS（`makensis`，GitHub Actions `windows-latest` 已预装）。

```powershell
# 1. 校验同步资源
python windows/scripts/sync-assets.py --check

# 2. 运行全部测试并打 Release 包（生成 ZIP、setup.exe 与 SHA256SUMS.txt）
./windows/scripts/build-windows.ps1 -Version "0.10.2"
```

产物输出到 `windows/dist/`：

- `QingYu-v0.10.2-win-x64.zip`（免安装便携版）
- `QingYu-v0.10.2-win-x64-setup.exe`（每用户 NSIS 安装包，不要求管理员权限）
- `SHA256SUMS.txt`

### 从源码直接运行

```powershell
cd windows
cargo run -p qingyu-app
```

CLI 示例：

```powershell
cd windows
cargo run -p qingyu-cli -- providers --json
cargo run -p qingyu-cli -- format "嗯，产品评审会定在明天下午三点半。" --scene general
cargo run -p qingyu-cli -- health --local-agent
```

## 轻量识别与键盘操作

需要边录边识别时，在「识别与润色 → 本机识别」选择 [X-ASR](../docs/LOCAL_ASR.md#x-asr)。可复制安装提示词，也可以用 `qingyu-cli.exe health --local-engine xasr --json` 检查 18414 上的本机服务。需要日语时可切回 SenseVoice 或千问。

在「识别与润色 → 本机识别」可选 [SenseVoice](../docs/LOCAL_ASR.md#sensevoice)。兼容服务已在 8412 上运行时可直接复用。与千问同时使用时，可在 18413 启动独立的 SenseVoice 服务。点「复制安装提示词」交给本机 AI 助手配置端口、按需设置登录启动并用合成音验收。

电脑较旧或内存较小时，可选 [Paraformer](../docs/LOCAL_ASR.md#paraformer)。它以中文为主，不加标点，强烈建议同时开启 AI 润色。

使用 Alt+Space 听写后，若前台窗口发生变化，在获得焦点的提示框中用 ↑↓ 选择，Enter 确认，Esc 取消。默认选中「仅复制到剪贴板」。

## 可选：配置 Windows 本机千问 Qwen3-ASR

若想完全离线运行（不依赖任何云端 API Key）：

1. 在 `%LOCALAPPDATA%\QingYuIME\LocalASR` 下准备 Python 虚拟环境（`.venv\Scripts\python.exe`）并安装 `qwen-asr`（有 NVIDIA GPU 建议配合 CUDA 版 PyTorch）。
2. 将 `Qwen3-ASR-0.6B` 模型权重目录放入上述目录，或在清语「引导 / 识别与润色」页面点击「选择模型文件夹」。
3. 在「识别与润色 → 本机识别」点「启动」即可使用，不会修改开机设置。也可以点「开启常驻」，让服务在每次登录时自动启动。清语会以无窗口模式启动 `qingyu_local_win.py` 并监听 `127.0.0.1:18412`（若检测到 `127.0.0.1:8412` 已有共用服务，会自动退让不重复占显存/内存）。

4. 开启常驻并使用默认地址时，清语运行期间会定期检查服务。两个端口都离线且常驻进程已退出时，清语会尝试恢复一次。点「重新检测」可再次尝试。恢复后点「重试识别」处理暂存录音。TaroBird 和独立的 SenseVoice 服务仍由各自的启动程序管理。

## 隐私与安全说明

- 所有 HTTP 客户端禁用重定向（`redirect::Policy::none()`），非本机回环地址强制要求 `https://`。
- 个人词库热词（`words`）**仅**发送给本机千问服务，绝不随云端识别请求发送。AI 润色时只附上和这段话读音相近的词条，最多 8 个。
- 所有错误日志与界面提示在展示前均对已知密钥执行最长优先脱敏（`[REDACTED]`）。
- CI 见 `.github/workflows/windows-ci.yml`，在 `windows-latest` 上自动执行资源一致性校验、单元测试、Release 构建与产物上传。
