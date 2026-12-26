# 清语开发与测试参考

[返回中文首页](../README.zh-CN.md) · [架构](DESIGN.md) · [安全说明](../SECURITY.md)

## 界面语言与首页截图

清语默认按 macOS 的首选语言顺序选择简体中文、英语或日语。没有匹配时使用简体中文。欢迎页左下角和主窗口侧栏顶部的地球菜单都能切换语言。选择保存于应用偏好设置，识别语言、个人词库和用户草稿独立保留。系统权限弹窗跟随 macOS。

界面文案用 `uiText` 包装，中文原文作键，英日译文位于 `Sources/QingYuApp/Resources/{en,ja}.lproj/Localizable.strings`。插值按出现顺序标为 `{0}`、`{1}`，翻译可调整顺序。不要把识别结果、词库内容或发给模型的指令作为界面文案翻译。

在构建完成后可离屏生成预览，使用模拟数据，默认输出简体中文。单独查看时将 `--language` 设为 `en`、`ja` 或 `zh-Hans`。

```sh
dist/QingYu.app/Contents/MacOS/QingYuApp --render-previews .build/preview-ja --language ja
(cd windows && cargo build -p qingyu-app)
PYTHON=/path/to/python ./scripts/render-readme.sh
```

最后一条命令刷新三个 README 和网站用的全部图片：`docs/assets/home` 里是横幅、功能卡和长图，`docs/assets/pages` 里是每一页的截图，都有深色版。横幅 `live*.webp` 会动，`hero-banner*.webp` 是给「减少动态效果」用的静态版，`docs/assets/hero-banner*.png` 用作分享链接的配图。三种语言依次用低优先级渲染。其中的 Windows 界面由 Windows 版程序在 macOS 上自行渲染，`PYTHON` 要指向装有 Pillow 的 Python。英文文件名带 `-en`，日文带 `-ja`，中文没有语言后缀。发布时请同时核对三个 README 和网站的安装包版本、语言说明及截图。

## 网站

`docs/` 就是网站，由 GitHub Pages 直接发布。三种语言的页面都由 `scripts/site/page.html`（版式）和 `scripts/site/words.json`（文字，每条依次是中、英、日）生成，不要直接改 `docs/**/index.html`：

```bash
python3 scripts/build-site.py            # 改完文字、版式或 README 的下载版本后运行
python3 scripts/build-site.py --check    # 只检查有没有漏跑
python3 -m http.server -d docs           # 本机预览
```

标题和例句用的字体只带页面上出现的字。改了 `written.*` 或 `spoken.*` 的文字，要加 `--fonts 目录` 重新裁一次，目录里放 [Google Fonts](https://github.com/google/fonts) 的 `NotoSansSC`、`NotoSerifSC`、`NotoSansJP`、`NotoSerifJP`、`SourceSans3`、`SourceSerif4`（`.ttf`）。那颗珠用的是 App 的着色器，改 `pearl.wgsl` 时也要改 `docs/assets/site/pearl.js`。

## 从源码编译与打包（需 macOS 14+ 与 Xcode 命令行工具）

```bash
git clone https://github.com/cloveric/tarovoice.git
cd tarovoice

# 1. 编译 Release 版并生成 dist/QingYu.app（含完整 .icns 图标与 dist/qingyu-cli）
./scripts/build-app.sh release

# 2. 启动应用（数据独立存于 ./data，不污染其他目录）
./scripts/run.sh

# 3.（可选）打包成可直接拖拽安装的 DMG（dist/QingYu-v0.11.3-arm64.dmg）
./scripts/build-dmg.sh 0.11.3

# 4.（可选，维护者发布）使用本机 Apple Developer ID 签名并公证
# SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
# NOTARY_PROFILE="your-notarytool-profile" \
#   ./scripts/build-dmg.sh 0.11.3
```

---

维护者请注意，正式签名中的证书主体和团队标识可被查看。开发者签名会重新构建应用，只有签名、可选公证和校验均成功后才会替换同名 DMG。打包失败时请勿上传目录中遗留的旧包。

## 命令行工具（`qingyu-cli`）

macOS 可从[发布页](https://github.com/cloveric/tarovoice/releases/latest)下载独立的 Mac CLI ZIP。解压后在 `QingYu-CLI` 目录运行 `./qingyu-cli --help`。Windows 安装版和便携版内含 `qingyu-cli.exe`。下方示例使用源码编译后的 Mac 路径。

桌面应用会加载内置常用词表（common-words.txt），两端 CLI 默认省略这份词表。复核同音纠错时，请在桌面应用中验证，并在评测记录里注明是否加载了词表。

桌面端的「参考当前窗口」只在实时听写时启动。新装或配置缺少 useWindowContext 时默认为开，已保存的布尔值原样保留。「读音很像的词直接改对」关闭时不读取窗口。两个 CLI 不读取前台窗口，也不会隐式读取管道或终端历史。在项目根目录运行 `swift test --filter WindowContext`，或在 `windows/` 运行 `cargo test --workspace --locked window_context`，可用同一组 [合成用例](../eval/window_context_cases.json) 复核匹配、干扰和撤销。原生输入框的可读性与按键延迟需要另外实测。

在 macOS 完成 release 构建后，可用以下命令对比「参考当前窗口」开关前后的本机处理耗时。每个样本交替运行两种模式，先预热，再统计墙钟时间和本线程 CPU 时间。第二组复用固定的模型回复。两组都不调用服务，也不包含读取窗口、录音、推理或上屏的耗时。

```bash
bin="$(swift build -c release --show-bin-path)"
xcrun swiftc -parse-as-library -O -I "$bin" eval/benchmark_window_context.swift \
  "$bin/QingYuCore.o" -o .build/benchmark-window-context
.build/benchmark-window-context 60
```

`--data-dir` 用于切换设置和词库目录。Windows CLI 仍可调用系统凭据。手写配置时请注意，`rewritePresetID` 大小写敏感。启用 AI 润色但拼错字段名时，程序可能回退到默认的在线服务。离线试用可以指定一个全新空目录，保留默认关闭的 AI 润色和音频上传设置。

```bash
./dist/qingyu-cli providers          # 列出本机与全部在线 ASR 预设及环境变量名
./dist/qingyu-cli health --json      # 检查当前引擎健康 / 配置状态
./dist/qingyu-cli format "嗯，把 Git Hub 上的原型跑通。" --scene general
./dist/qingyu-cli format "Of course, it can." --scene general --json
./dist/qingyu-cli format "明日の午後3時に会議を始めます。" --scene general --json
./dist/qingyu-cli transcribe /path/to/audio.wav --scene chat --json
./dist/qingyu-cli health --local-engine xasr --json
./dist/qingyu-cli transcribe /path/to/audio.wav --local-engine xasr --json
./dist/qingyu-cli conflicts          # 检查词库重复与别名冲突
```

---

本机预设参数 `--local-engine qwen|sensevoice|paraformer|xasr` 只在本次 health 或 transcribe 命令中生效。[X-ASR 安装和流式回归测试](LOCAL_ASR.md#x-asr)使用单独的本机服务。

## 评测基线与验证状态

以下数据来自本机与持续集成测试。

### 1. 自动化测试（已通过）

| 检查项 | 命令 | 结果 |
| :--- | :--- | :--- |
| 核心库单元测试（含云端协议 Mock 与 173 条 AI 润色质量基线） | `swift test` (`QingYuCoreTests`) | **139 / 139 通过** |
| 应用状态、直接上屏与密钥不落盘测试 | `swift test` (`QingYuAppTests`) | **148 / 148 通过** |
| Swift 6 严格并发模式编译 | `swift build -Xswiftc -swift-version -Xswiftc 6` | **通过** |
| Windows 版 Rust 工作区单元测试（在 Mac 上运行，含 173 条共用 AI 润色质量基线） | `cargo test --workspace --locked` | **279 / 279 通过** |
| Windows x64 持续集成测试（Rust 工作区） | `cargo test --workspace --locked` | [测试与正式包冒烟验证通过](https://github.com/cloveric/tarovoice/actions/runs/50697151089) |
| Python 评测脚本、常驻服务与手机桥接单元测试 | `python3 -B -m unittest discover -s eval -p 'test*.py'` | **30 / 30 通过** |
| Release 打包、签名与 DMG 校验 | `build-app.sh release` + `codesign` + `build-dmg.sh` | **通过（本地构建与磁盘镜像校验，正式包见 GitHub Releases）** |

### 2. 本机 Qwen3-ASR 0.6B 合成语音基线（⚠️ 非真实人声）

基于 16 条 macOS `say` + `ffmpeg` 噪声合成样本（详见 [eval/results/synthetic-baseline.md](../eval/results/synthetic-baseline.md) 与 [eval/README.md](../eval/README.md)）：

| 指标 | 原始识别 | 安全整理后 | 说明 |
| :--- | :---: | :---: | :--- |
| 样本成功率 | 16 / 16 | 16 / 16 | Apple Silicon Mac 本机 `127.0.0.1:8412` |
| 混合错误率（MER） | `7.2%` | **`6.0%`** | 主要误差来自 `say` 合成中英混读与口语数字 |
| 专词命中率 | `23/29` | **`25/29`** | `Swift UI → SwiftUI`、`A P I → API`、`XCode → Xcode` |
| 否定词保留率 | `7/7` | **`7/7`** | 100% 保留，零误删 |
| 延迟 / 吞吐 | P50 `737 ms` · P95 `1955 ms` | 平均 RTF `0.13` | 端到端 P50 `805.5 ms` |

### 3. 尚未完成 / 需用户本机实测的部分

- **在线 ASR 实网联调**：当前 7 家在线协议通过离线 `URLProtocol` Mock 验证请求头、请求体、鉴权与响应解析，尚未在 CI 中发起真实付费调用。如发现任一服务商返回字段变更，欢迎提 Issue！
- **真实人声评测**：合成语音不能代表真实口音、语速与嘈杂环境，欢迎使用 `eval/run_eval.py` 放入自己的录音对比本机与云端（`eval/real_audio/` 已在 `.gitignore` 中忽略）。
- **多目标 App 实机上屏矩阵**：在授予辅助功能权限后，可按 `eval/app_matrix.template.json` 在微信、飞书、Slack、Cursor、备忘录、浏览器等应用中实测。
- **已知局限**　即使校验了前台进程和可用的焦点元数据，投递时仍可能切窗，编辑器也可能忽略粘贴。CSV 导入暂不支持跨行引号字段。

---

## Mac App Store 准备

执行 `./scripts/prepare-store.sh` 可在项目内独立预检当前源码。商店版尚未送审，跨应用上屏仍需沙盒实测。详见[上架准备与验收清单](MAC_APP_STORE.md)。

## 目录结构

```text
tarovoice/
├── Package.swift                 # 纯 SwiftPM 工程（macOS 14+，零外部依赖）
├── Sources/
│   ├── QingYuCore/               # 纯 Foundation 核心（模型/拼音/词库/安全排版/多云 ASR/管线）
│   ├── QingYuApp/                # 原生 SwiftUI + AppKit 应用（向导/浮窗/设置/词库/钥匙串/图标）
│   └── QingYuCLI/                # 命令行调试与评测工具
├── Tests/
│   ├── QingYuCoreTests/          # 核心、回归与离线云端 Mock 测试
│   └── QingYuAppTests/           # 状态、浮标、直接上屏与隐私落盘测试
├── scripts/
│   ├── build-app.sh              # 编译并打包 dist/QingYu.app + AppIcon.icns
│   ├── build-dmg.sh              # 制作可拖拽安装的 DMG 镜像
│   ├── run.sh                    # 使用独立 ./data 目录启动应用
│   └── smoke-test-asr.sh         # 本机合成语音烟测脚本
├── eval/                         # 可复现评测脚本、模板与脱敏合成基线
└── docs/                         # 宣传图、界面截图、API 指南、本地部署与架构文档
```
