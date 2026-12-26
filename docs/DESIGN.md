# 清语输入法架构与 UI 设计说明

## 1. 为什么中文语音输入法不能只是“听写粘贴器”

海外 Typeless / Wispr Flow 的核心体验是「按一下说话 → LLM 润色 → 直接粘贴」，但在**中文高频输入**场景下，还有三个刚需：

1. **中英混输与同音词**：`Qwen3-ASR`、`GitHub`、`API`、`轻量/清亮`、`原型/圆形`、`部署/部属` 等；纯黑盒粘贴容易悄悄写错字，需要**词库别名 + 非侵入式同音建议芯片**。
2. **可控的选词、透明改动与回退**：中文不同场景（聊天 vs 邮件 vs 笔记 vs 代码）对语气与标点差异极大。默认展示**一个可编辑结果**与清晰的 `上屏 / 取消 / 复制`，把 `改动 / 建议 / 其他候选 / 联想` 折叠进按需抽屉；高风险改写（中途改口、否定词、人名、数字、口语数字规整）**默认仅作建议，不静默覆盖**，并支持逐项撤销（保留不重叠的手动编辑）与一键恢复原文。
3. **联想与续写**：说完“明天下午三点半开产品评审会。”后，往往还要补“请大家提前看下文档。”或“会议链接我稍后发群里。”——将中文输入法熟悉的**联想条**带入语音候选面板。

## 2. 形态取舍：非激活浮窗 vs InputMethodKit

| 维度 | 浮窗 + 全局快捷键（当前） | `InputMethodKit` 系统输入法（后续可选） |
| :--- | :--- | :--- |
| 与 Typeless 相似度 | 极高，无需切换现有键盘输入法 | 出现在 macOS 输入法菜单，替代或并列拼音输入法 |
| 安装与权限 | 独立 `.app`，不改动 `~/Library/Input Methods/`；跨 App 上屏需辅助功能 | 需拷贝到 `~/Library/Input Methods/` 并在系统设置启用输入源 |
| 行内预编辑 / 精确光标 | 通过 AX 接口查询，不兼容场景平滑降级为剪贴板 | 系统原生 `firstRect` 与 `setMarkedText` |
| 剪贴板影响 | 粘贴后自动备份恢复 | 完全不触碰剪贴板 |
| 调试与迭代速度 | 极快 | 较慢（需重启输入法进程） |

因此我们将全部核心逻辑沉淀在纯 Foundation 的 `QingYuCore` 中，先以原生非激活浮窗 `NSPanel` 打磨体验，未来可无痛套上 `IMKInputController` 外壳。

## 3. ASR 与润色分层设计

- **ASR 层（本机优先 + 多云可选 BYOK）**：
  - **本机离线（默认）**：`LocalQwenASRClient` 只读连接 `http://127.0.0.1:8412`（硬性限制回环地址，禁用重定向）。零边际成本、音频绝不离开本机。
  - **在线云端（默认锁定，逐项授权）**：内置 **阿里千问 · 百炼**（DashScope Chat Completions `input_audio`）、**火山引擎 · 豆包语音**（v3 `recognize/flash`，支持单 Key 与 `App ID + Access Token`）、**Google Gemini Audio**、**Google Cloud STT v1**、**OpenAI**、**Groq**、**Deepgram** 与 **自定义 OpenAI 兼容接口**。
  - 统一安全约束：固定云端锁定官方 HTTPS 接口（阿里千问支持北京与新加坡）并拒绝回环绕过；自定义接口或外部 LLM 更换地址后自动清除原授权并要求重填密钥/环境变量名；录音开始即绑定识别目标（含重试）；挂载 `NoRedirectDelegate`、25 MB 音频上限、Google 接口仅用 `x-goog-api-key` 请求头、豆包严格校验 `X-Api-Status-Code == "20000000"`、multipart 上传不暴露原始文件名、错误响应脱敏截断（`[REDACTED]`）、健康检查仅核对元数据（不读取钥匙串密钥明文，禁止后台弹窗，不发付费请求）。
- **润色层（双轨）**：
  - **默认本地确定性规则引擎**：覆盖词库别名（防链式替换）、口水词（保护引号/反引号）、中英空格、标点规范、分点排版（排除“第一名/第二名”）。
  - **可选外部 LLM 文本润色（BYOK，仅传纯文本）**：受 `allowExternalTextPolish` 与隐私应用黑名单双重保护；超时或处于隐私应用时自动降级为本地规则。

## 4. 隐私与防误插机制

- **隐私应用强制本机**：`DictationPipeline.makeASRClient(for:)` 优先检查 `privateAppBundleIDs`（密码管理器、钥匙串、终端等），命中时强制返回 `LocalQwenASRClient`，禁用外部润色，跳过历史记录与自动学习。
- **词库不整份外发**：个人词库热词仅在本机回环识别时传入，云端识别请求一律不附带。AI 润色请求只带正文里已出现的词条（最多 10 个）和读音与正文相近的词条（最多 8 个）；判断一次修改要不要记住时，只发送改动的那几个词。
- **密钥零落盘**：`SecretStore` 支持 macOS 钥匙串（`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`）、内存会话、环境变量三种方式；`settings.json` 仅保存非敏感配置。
- **焦点守卫（`FocusGuard`）**：录音开始记录 PID + Bundle ID；上屏前再次核对，切窗时暂停粘贴并提供「切回原 App / 插入当前 App / 仅复制」三选一；不匹配确认前不触碰剪贴板。

## 5. 目录结构

```text
tarovoice/
├── Package.swift
├── README.md / README.zh-CN.md / README.ja.md
├── docs/
│   ├── DESIGN.md / PROVIDERS.md / LOCAL_ASR.md
│   └── assets/                  # 应用图标、徽章，以及首页图片（home）和每一页的截图（pages）
├── Sources/
│   ├── QingYuCore/              # 纯 Foundation 核心（模型/拼音/词库/排版/联想/多云 ASR/润色/管线）
│   ├── QingYuApp/               # 原生 SwiftUI + AppKit 应用（向导/主窗口/菜单栏/浮窗/钥匙串/图标）
│   └── QingYuCLI/               # 命令行端到端调试工具
├── Tests/
│   ├── QingYuCoreTests/         # 核心、回归与离线 URLProtocol 云端 Mock 测试
│   └── QingYuAppTests/          # ViewModel 状态与隐私落盘测试
├── scripts/                     # build-app.sh / build-dmg.sh / run.sh / smoke-test-asr.sh
└── eval/                        # 可复现评测套件、模板与脱敏合成基线
```
