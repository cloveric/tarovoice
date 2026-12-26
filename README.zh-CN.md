<div align="center">

[English](README.md) &nbsp; · &nbsp; **简体中文** &nbsp; · &nbsp; [日本語](README.ja.md)

<a href="https://github.com/cloveric/tarovoice/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/live-dark.webp"><source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/home/hero-banner.webp"><img src="docs/assets/home/live.webp" width="100%" alt="清语输入法：按住一个键说话，整理好的文字落进团队聊天的输入框"></picture></a>

# 清语输入法 · Mac 和 Windows 上的本地语音输入

按住一个键说话，松开，整理好的文字就落在光标处。回消息、记想法、写代码都一样。**清语**会记住你改过的人名和术语，识别与整理都可以留在本机。

**v0.11.2 更新** · [「参考当前窗口」默认开启](#最近更新)。

<a href="https://github.com/cloveric/tarovoice/releases/download/v0.11.2/QingYu-v0.11.2-arm64.dmg"><img src="docs/assets/badges/download-zh.svg" width="244" height="56" alt="下载 Mac 版 · Apple 芯片" /></a> &nbsp; <a href="https://github.com/cloveric/tarovoice/releases/download/v0.11.2/QingYu-v0.11.2-win-x64-setup.exe"><img src="docs/assets/badges/download-win-zh.svg" width="244" height="56" alt="下载 Windows x64 安装包" /></a>

[Windows 免安装版](https://github.com/cloveric/tarovoice/releases/download/v0.11.2/QingYu-v0.11.2-win-x64.zip) &nbsp; · &nbsp; [Mac CLI ZIP](https://github.com/cloveric/tarovoice/releases/download/v0.11.2/QingYu-CLI-v0.11.2-macos-arm64.zip) &nbsp; · &nbsp; [SHA-256](https://github.com/cloveric/tarovoice/releases/download/v0.11.2/SHA256SUMS.txt) &nbsp; · &nbsp; [版本说明](https://github.com/cloveric/tarovoice/releases/tag/v0.11.2)

Mac 版已签名并公证，适用于 macOS 14 及以上。Windows 版暂未签名。

<p>
  <a href="https://github.com/cloveric/tarovoice/releases/tag/v0.11.2"><img src="docs/assets/badges/tag.svg" height="22" alt="QingYu v0.11.2" /></a>
  <a href="https://github.com/cloveric/tarovoice/releases/latest"><img src="docs/assets/badges/mac.svg" height="22" alt="macOS 14+" /></a>
  <a href="https://github.com/cloveric/tarovoice/releases/latest"><img src="docs/assets/badges/windows.svg" height="22" alt="Windows 10 / 11" /></a>
  <a href="https://github.com/cloveric/tarovoice/releases/tag/v0.11.2"><img src="docs/assets/badges/verified-zh.svg" height="22" alt="Apple 已公证" /></a>
  <a href="LICENSE"><img src="docs/assets/badges/license.svg" height="22" alt="Apache 2.0" /></a>
</p>

[最近更新](#最近更新) · [开始使用](#开始使用) · [快捷键与上屏](#快捷键与上屏) · [识别引擎](#选择识别引擎) · [记住写法](#教清语记住写法) · [AI 润色](#ai-润色) · [其他功能](#其他常用功能) · [隐私](#数据与隐私) · [构建](#从源码构建)

</div>

<p align="center">
  <a href="#快捷键与上屏"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-dictate-dark.webp"><img src="docs/assets/home/card-dictate.webp" width="49%" alt="按住一个键，说完就出字。字直接落在光标处，用哪个键、怎么按都能换。"></picture></a>
  <a href="#选择识别引擎"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-live-dark.webp"><img src="docs/assets/home/card-live.webp" width="49%" alt="边说，边看见字。选 X-ASR，中英文边说边显示，说完再整理成定稿。"></picture></a>
  <a href="#教清语记住写法"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-learn-dark.webp"><img src="docs/assets/home/card-learn.webp" width="49%" alt="改过一次，它就记住。在输入框里把石燕改成时砚，之后听成这样会直接写对。"></picture></a>
  <a href="#ai-润色"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-polish-dark.webp"><img src="docs/assets/home/card-polish.webp" width="49%" alt="口语变成能发的字。去掉口水词，改口只留最后一句，三档整理程度。"></picture></a>
  <a href="#快捷键与上屏"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-tone-dark.webp"><img src="docs/assets/home/card-tone.webp" width="49%" alt="换个语气，换种语言。风格、翻译、翻译＋风格各配一个键，七种风格，四种语言。"></picture></a>
  <a href="#选择识别引擎"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-local-dark.webp"><img src="docs/assets/home/card-local.webp" width="49%" alt="声音留在你的电脑里。四个本机模型不联网也能用，另有八种在线接口。"></picture></a>
  <a href="#ai-润色"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-language-dark.webp"><img src="docs/assets/home/card-language.webp" width="49%" alt="说哪种语言，就写哪种语言。中英日可以混着说，开了 AI 润色也还是原来的语言。"></picture></a>
  <a href="#其他常用功能"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-history-dark.webp"><img src="docs/assets/home/card-history.webp" width="49%" alt="说过的话，不会丢。麦克风断开、睡眠或意外退出后，录音七天内都能重试。"></picture></a>
</p>

## 最近更新

从 0.9 到 0.11，清语里里外外换了一遍。Mac 和 Windows 一起换的。

| | 以前 | 现在 |
| --- | --- | --- |
| **样子** | 四套配色 | 一颗会发光的玻璃珠，八种颜色，深浅都有。图标是同色的小凤凰 |
| **说话时** | 一根细条 | 桌面上浮着一颗大珠，跟着声音动。点一下结束，也可以拖走 |
| **快捷键** | 听写键 | 说话、风格、翻译、翻译＋风格，各配一个键，不够还能再加 |
| **记住写法** | 去历史记录里修订 | 在输入框里改对一次就行 |
| **同音人名** | 只听读音 | 还会参考当前窗口里的前文，只在本机对照，可以关掉 |
| **本机模型** | 三个 | 加了省内存的 Paraformer，旧电脑也能用 |
| **设置** | 一页堆着许多说明 | 一行一件事：左边是名字，右边是开关 |

[完整更新日志](CHANGELOG.md)

## 开始使用

1. **选一个识别引擎。** 已在用 TaroBird 的本机服务，先点「重新检测」。新用户可选 SenseVoice、Paraformer、X-ASR 或千问，点「复制安装提示词」交给本机 AI 助手配置和测试。模型与运行环境需要单独安装。也可以照着[本机安装指南](docs/LOCAL_ASR.md)操作。
2. **打开麦克风权限。** Mac 跨应用上屏还需要辅助功能权限。在输入框里按 <kbd>Option</kbd> + <kbd>Space</kbd>，Windows 上按 <kbd>Alt</kbd> + <kbd>Space</kbd>。说完再按一次。
3. **接着写就行。** 新安装默认直接上屏。需要先检查文字，在浮标弹出栏关掉「直接上屏」。浮窗挡住光标时，把它移到顺手的位置，本次使用期间会记住。

**英文术语会自动写对。** 这一步在本机完成，不用大模型，也不用联网。

| 输入 | 整理后 |
| --- | --- |
| 明天把 Git Hub 上的 A P I 文档发给我。 | 明天把 **GitHub** 上的 **API** 文档发给我。 |

## 一颗会发光的珠

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/pearls-dark.webp"><img src="docs/assets/home/pearls.webp" width="100%" alt="八颗玻璃珠：霞、海、玉、桃、紫、琥珀、月白、墨晶"></picture>

首页中间的珠，点一下就能说话，说完留在首页，可以复制。在别的应用里按快捷键，桌面上会浮起一颗大珠，跟着你的声音发光。在「主题」里选颜色，窗口的底色跟着变。喜欢细一点的，选「长条小球」。

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/platforms-dark.webp"><img src="docs/assets/home/platforms.webp" width="100%" alt="Mac 上的快捷键与翻译页，和 Windows 上的主题页"></picture>

<details>
<summary><b>看看每一页</b></summary>
<br>
<p align="center">
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/home-dark.webp"><img src="docs/assets/pages/home.webp" width="49%" alt="首页"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/shortcuts-dark.webp"><img src="docs/assets/pages/shortcuts.webp" width="49%" alt="快捷键与翻译"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/learning-dark.webp"><img src="docs/assets/pages/learning.webp" width="49%" alt="行为联想及词库"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/modes-dark.webp"><img src="docs/assets/pages/modes.webp" width="49%" alt="场景与排版"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/engines-dark.webp"><img src="docs/assets/pages/engines.webp" width="49%" alt="识别与润色"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/theme-dark.webp"><img src="docs/assets/pages/theme.webp" width="49%" alt="主题"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/history-dark.webp"><img src="docs/assets/pages/history.webp" width="49%" alt="历史记录"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/privacy-dark.webp"><img src="docs/assets/pages/privacy.webp" width="49%" alt="权限与隐私"></picture>
</p>
</details>

## 快捷键与上屏

| 键 | 说完得到什么 | 默认按键 |
| --- | --- | --- |
| **说话键** | 你说的话，整理好 | <kbd>⌥</kbd> + <kbd>空格</kbd>，Windows 是 <kbd>Alt</kbd> + <kbd>空格</kbd> |
| **取消键** | 停下，什么都不写 | <kbd>Esc</kbd> |
| **风格键** | 同一句话，换成温暖亲和、严谨专业等语气 | 自己录 |
| **翻译键** | 英语、中文、日语或韩语的译文 | 自己录 |
| **翻译＋风格键** | 译文，直接是那种语气 | 自己录 |

都在 **快捷键与翻译** 里设置，点右边的按键就能换。单键、组合键都行，可以选「按住说话」或「按键切换」。单独录入左、右 Control 也能长按说话。想省事，直接选长按右 Option（Windows 为右 Alt），或者「右 Ctrl × 2」：双击开始，再双击结束。切回预设会保留上次录制的键。

**说到一半想取消，按取消键。** 按住说话时不用先松手，正在识别或上屏前润色时也能取消。

**风格和翻译不影响平时的听写。** 不够用就在「更多快捷键」里继续添加。听写设为长按右 Option 时，把翻译设为 ⌥ + 空格，说话途中加按空格也能改成翻译。点桌面浮标或菜单栏（Windows 是托盘）图标，还能在快捷面板里选好语言和风格，平时的听写键就按它们来，随时可以关掉。

结果由 AI 润色里配置的服务生成，不必打开润色开关。失败时浮窗显示原文，可以重试或复制，不会自动上屏。隐私应用里不能使用。

说完后默认不弹提示。想知道粘贴快捷键有没有发出去，在 **快捷键与翻译** 打开「上屏后提示一下」。终端没出字时，点提示上的复制图标取回本次文字，也可以从浮标的面板或历史记录里复制，再手动粘贴。Windows 可为[常用终端和远程桌面](windows/README.md)单独选择 **Ctrl+V**、**Ctrl+Shift+V** 或 **Shift+Insert**。清语不会替你按回车。

## 选择识别引擎

常说日语，选 SenseVoice 或千问。中英文混说，想边说边看，选 X-ASR。平时说中文或电脑较旧，可选 Paraformer。SenseVoice、Paraformer 和 X-ASR 都建议开启 AI 润色。四个本机引擎都需要另行配置模型和服务。

| 你想怎么用 | 建议选择 | 连接方式 |
| --- | --- | --- |
| 短消息快速出字 | [SenseVoice · 轻量](docs/LOCAL_ASR.md#sensevoice) | 可在 CPU 上运行，独立服务使用 `18413`，可与千问同时运行。 |
| 平时说中文，或电脑较旧 | [Paraformer](docs/LOCAL_ASR.md#paraformer) | 内存占用不到 SenseVoice 的一半。以中文为主，不加标点，强烈建议开启 AI 润色。默认端口 `18415`。 |
| 中英混说，边录边识别 | [X-ASR](docs/LOCAL_ASR.md#x-asr) | 可在光标处实时预览。默认端口 `18414`，暂不支持日语。 |
| 复用 TaroBird 的服务 | [Qwen3-ASR](docs/LOCAL_ASR.md) | 默认检查 `8412`。清语可选的千问常驻服务使用 `18412`。 |
| 已有云端 API Key | [八种在线接入方式](docs/PROVIDERS.md) | 阿里千问、豆包、Gemini、Google STT、OpenAI、Groq、Deepgram 或兼容接口，费用以服务商为准。 |

跳过欢迎页也可以在 **识别与润色 → 本机识别** 配置。`8412` 上已有兼容的 SenseVoice 服务也能复用。界面支持中文、英文和日文，能听懂哪些语言取决于所选模型。

**边说边看草稿。** 选择 **X-ASR** 并打开「在输入框实时预览」。Mac 在光标旁或录音浮窗显示，说完才写入定稿。Windows 开启直接上屏后，可在支持的输入框里实时更新。录音时按 <kbd>Esc</kbd> 可取消。

[首次安装 X-ASR](docs/LOCAL_ASR.md#x-asr) · 已经能实时预览的用户直接更新清语即可。仅当服务不支持预览时，才需要[更新服务脚本](scripts/xasr-worker.cjs)并重启，无需重新下载模型。

## 教清语记住写法

**把 AGY 写成了 HY，是听错了，还是润色改错了？**

打开 **历史记录 → 修订**，对照原始识别与上屏结果。把 `HY` 改回 `AGY`，保存即可。检测到的纠正已默认勾选，只需取消不想记住的项。`WHY` 里的字母不会跟着变。

只改一个字也会考虑上下文。例如把「时机测试」改成「实机测试」，可以连着「测试」一起记。修订后仍能补选词条，也能撤销学习、保留修订。已经发出去的消息不受影响。平时直接在输入框里改对就行，不用回到历史记录。

旧版把一个姓名拆成两段学错了？在历史记录里重新打开那条修订，保留勾选的完整姓名，点「记入词库」。即使词库里已有全名，清语也会合并能核实的两段旧记录。点「撤销学习」可以恢复词库，修订过的文字会保留。

**有两个读音相同的人名？** 在「行为联想及词库」确认「读音很像的词直接改对」和「参考当前窗口」均已开启。比如词库里有「林辰宇」和「林晨雨」，刚才的消息提到了「林晨雨」，清语就多了一条选对写法的线索。松键时只用已经找到的线索，不等窗口响应。

## AI 润色

本机规则可以单独使用。SenseVoice 出字快，遇到口述长句时，开启 **AI 润色** 可以辅助纠错、断句和补标点，也会多一段等待时间。启用后默认每句都润色，已有的字数、时长偏好保持不变。

润色时直接采用 AI 的表达，即使整段重写也可以随时查看原文。没有要求翻译时，若模型把整句翻成另一种语言，清语会优先保留原语种。

- **本机运行** · Ollama、LM Studio、llama.cpp 或 MLX。
- **使用自己的密钥** · DeepSeek、千问、豆包、Gemini、OpenAI、Groq 或兼容服务。
- **想控制表达方式** · 可选整理程度、语气或添加自己的要求。等待超时时先用本机结果，稍后有可用的润色稿再决定是否采用。

## 其他常用功能

**说过的话不丢。** 上一段还在识别时可以直接说下一段。麦克风断开、电脑睡眠或程序意外退出后，录音可以重试，最多保留 7 天。隐私应用里的录音不保留。

- **词库** · 加入人名和项目名，可按词条、拼音、首字母或别名搜索，支持 JSON 导入导出。
- **场景** · 聊天、代码、邮件、笔记各有排版方式，也可以按当前应用自动选。
- **标点** · 标准标点、空格断句、极简留空三种风格，可以只在聊天里生效。
- **联想短语** · 说完点一下就能接上常用句，也可以添加自己的规则。
- **桌面浮标和菜单栏** · 不开主窗口也能开始听写、切换模式、复制最近的结果。
- **应用内更新** · 从 GitHub Releases 检查新版本，下载校验后再安装。

## 数据与隐私

- 选择本机识别时，**声音留在设备上**。云端识别要逐家授权，识别请求不附个人词库。
- 启用在线润色后会发送本机纠正过的正文，拼写提示最多重复正文中已经出现的 10 个词条，另附最多 8 个和正文读音相近的词条。如需全程离线，可选本机润色。
- **参考当前窗口**默认开启，升级时保留已保存的选择。开启后，桌面端在录音时尝试读取光标前文、窗口标题和输入框上方的可见文字，只在本机与词库比对。窗口内容不会追加到识别或润色请求中。应用没有提供文字时，照常听写。
- **自动记住你的修改**：为了看出你改了哪个词，清语在上屏后约一分钟内读取当前输入框，你还在改时最长三分钟。内容只在本机内存里比对，存下来的只有「听错的词 → 正确的词」。开着 AI 润色时，只把改动的那几个词发给你选的润色服务，由它判断要不要记。密码框和隐私应用不读，可在「行为联想及词库」关闭。
- 隐私应用使用本机识别与规则整理，不记录历史，上屏前先确认。密钥可存系统凭据库、仅在本次会话使用，或通过环境变量读取。详见[数据处理说明](SECURITY.md)。

## 从源码构建

<a href="https://github.com/cloveric/tarovoice/actions/workflows/ci.yml"><img src="https://github.com/cloveric/tarovoice/actions/workflows/ci.yml/badge.svg?branch=main" height="22" alt="Mac CI" /></a> <a href="https://github.com/cloveric/tarovoice/actions/workflows/windows-ci.yml"><img src="https://github.com/cloveric/tarovoice/actions/workflows/windows-ci.yml/badge.svg?branch=main" height="22" alt="Windows CI" /></a>

Mac 端使用 SwiftUI 和 AppKit，无第三方 Swift 包依赖。[Windows 端](windows/README.md)使用 Rust 和 egui。获取[源码](https://github.com/cloveric/tarovoice)后，在项目根目录执行对应平台的命令。

### macOS

```sh
swift test
./scripts/build-app.sh release
```

### Windows

```powershell
cd windows
cargo test --locked --workspace
cargo build --release --locked --workspace
```

[开发指南](docs/DEVELOPMENT.md) · [架构](docs/DESIGN.md) · [评测](eval/README.md) · [更新日志](CHANGELOG.md) · [参与贡献](CONTRIBUTING.md)

## 致谢

感谢 [**LINUX DO 社区**](https://linux.do/) 在日常听写、终端输入、本机模型和快捷键方面的实测反馈。许多细节都来自大家使用时遇到的具体问题。

TaroBird 系列 · [Apache 2.0](LICENSE) · [第三方声明](NOTICE) · [反馈问题](https://github.com/cloveric/tarovoice/issues)
