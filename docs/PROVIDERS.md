# 在线语音识别（ASR）API 申请与配置指南

如果你不想在电脑上安装本地模型，可以任选下面的一家在线语音识别服务，**获取 API Key → 粘贴进清语 → 勾选上传授权** 即可使用（3 步向导或侧边栏「识别与润色」均可配置）。

**识别语言**　阿里千问、豆包、Gemini、OpenAI、Groq 与自定义兼容接口的新配置默认留空，不预填中文。留空时由服务端判断，实际支持的语言因模型而异。升级会保留已有选择。如果主要在中、英、日之间切换，可在「识别与润色 → 语音识别」展开对应服务的「高级参数」，清空原有的 `zh`。只用一种语言时也可以指定 `zh`、`en` 或 `ja`。Google Cloud STT 和 Deepgram 的语言格式见下文。界面语言与听写语言分别设置。

> **费用与隐私提醒**
> - 所有在线服务均采用 **BYOK（自带密钥）** 模式，费用由对应服务商按你的账号实际用量结算，清语不经过任何中间服务器。
> - 请先在对应控制台查看最新免费额度与单价，并建议设置消费限额。
> - 清语支持三种密钥存放方式：
>   - **钥匙串保存（推荐）**：存入本机 macOS 钥匙串，重启免重填，绝不写入 `settings.json`。
>   - **仅本次生效**：仅保存在内存，退出即清空。
>   - **环境变量**：适合开发者或在终端/CI 中使用 `qingyu-cli`。
> - 无论你选择哪家在线服务，**密码管理器、钥匙串与终端等隐私应用仍强制走本机**，且**个人词库不会随识别请求外发**；AI 润色只带正文里已出现的和读音相近的几个词条。

---

## 1. 阿里千问 · 百炼（推荐 · 国内直连中文强）

- **控制台**：<https://bailian.console.aliyun.com/cn-beijing/model/settings/api-key>
- **默认模型**：`qwen3-asr-flash`
- **默认接口**：`https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions`（使用 `input_audio` 多模态协议，而非 `/audio/transcriptions`）
- **环境变量名（可选）**：`DASHSCOPE_API_KEY`
- **配置要点**：
  1. 登录阿里云百炼，创建并复制你的 API Key。
  2. 在清语中点选「**阿里千问**」，粘贴 Key 并点击「**保存密钥**」，开启「**允许向阿里千问上传语音音频**」。
  3. 在欢迎页或「高级参数」选模型。[`qwen3-asr-flash`](https://help.aliyun.com/en/model-studio/qwen-asr-api-reference) 使用 Chat Completions。[`qwen-audio-3.1-asr-flash`](https://help.aliyun.com/zh/model-studio/qwen-audio-asr-http-api) 自动使用同地域的 `/api/v1/services/aigc/multimodal-generation/generation` 和原生语音参数。两者的额度及权限分别计算，请在百炼确认所选模型。
  4. 若账号位于国际站（新加坡），可在下方「高级参数」中一键切换为 **国际新加坡** 节点。

---

## 2. 火山引擎 · 豆包语音（国内直连 · 口语与混排佳）

- **控制台**：<https://console.volcengine.com/speech/app>
- **默认资源 ID**：`volc.bigasr.auc_turbo`（大模型录音文件识别极速版）
- **默认接口**：`https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash`
- **环境变量名（可选）**：`VOLC_ASR_API_KEY`（旧版双字段额外需 `VOLC_ASR_APP_KEY`）
- **配置要点**：
  1. 在火山引擎豆包语音控制台创建应用，并开通 **大模型语音识别极速版**。
  2. 若使用**新版单 API Key**：直接粘贴 API Key 即可。
  3. 若控制台提供的是 **App ID + Access Token**：在清语中将「火山鉴权方式」切换为 `App ID + Access Token`，分别粘贴并保存。
  4. [极速版接口](https://docs.volcengine.com/docs/doubao-voice/recording-file-recognition-lite-http?lang=zh)使用 `volc.bigasr.auc_turbo`。语言可填 `zh-CN`、`en-US` 或留空自动识别。

---

## 3. Google Gemini Audio（多模态 · 中英混排与技术词强）

- **控制台**：<https://aistudio.google.com/apikey>
- **默认模型**：`gemini-3.5-flash-lite`。已保存的设置保留原值。旧型号的访问条件与自动路由见 [Google 模型变更说明](https://ai.google.dev/gemini-api/docs/deprecations)。
- **环境变量名（可选）**：`GEMINI_API_KEY`
- **安全说明**：清语通过 `x-goog-api-key` HTTP 请求头发送密钥，**不会**把密钥拼接到 URL 查询参数 `?key=` 中。

---

## 4. Google Cloud Speech-to-Text v1（企业级标准转写）

- **控制台**：<https://console.cloud.google.com/apis/credentials>
- **默认语言**：`cmn-Hans-CN`（自动附带 `en-US` 和 `ja-JP` 备用语言）
- **环境变量名（可选）**：`GOOGLE_STT_API_KEY`
- **配置要点**：需在 Google Cloud 项目中启用 **Cloud Speech-to-Text API**，并创建受限的 API Key（建议限制为仅允许 Speech-to-Text API）。同样通过 `x-goog-api-key` 请求头传递。

---

## 5. OpenAI Transcribe（全球多语言高精度）

- **控制台**：<https://platform.openai.com/api-keys>
- **默认模型**：`gpt-4o-mini-transcribe`（可在高级参数切换 `gpt-4o-transcribe` 或 `whisper-1`）
- **环境变量名（可选）**：`OPENAI_API_KEY`

---

## 6. Groq Whisper Turbo（极速响应）

- **控制台**：<https://console.groq.com/keys>
- **默认模型**：`whisper-large-v3-turbo`
- **环境变量名（可选）**：`GROQ_API_KEY`

---

## 7. Deepgram Nova-3（多语低延迟）

- **控制台**：<https://console.deepgram.com/>
- **默认模型**：`nova-3`（语言 `multi`，默认开启 `smart_format` 智能标点）
- **环境变量名（可选）**：`DEEPGRAM_API_KEY`

---

## 8. 自定义 OpenAI 兼容接口

支持任何兼容 `POST /v1/audio/transcriptions`（`multipart/form-data`，字段 `model` + `file`，返回 `{"text": "..."}`）的服务：
- **远程服务**：必须使用 `HTTPS`，且不允许 HTTP 重定向。
- **更换地址需重新授权**：为防止修改地址后把原密钥发给陌生主机，内置 7 家服务均锁定官方 HTTPS 接口（阿里千问支持北京与新加坡两个官方节点）；**自定义 OpenAI 兼容接口**或**外部 LLM 润色接口**一旦修改 URL，清语会自动撤销原上传授权并要求重新配置密钥/环境变量名。
- **本机服务**（如 `http://127.0.0.1:8000/v1/audio/transcriptions`）：清语会自动识别为本机回环地址，**无需 API Key**，也**不会**把任何云端密钥发往明文回环地址。


## 接口参考与验证范围

可对照 [Gemini 音频](https://ai.google.dev/gemini-api/docs/audio)、[Cloud STT v1](https://docs.cloud.google.com/speech-to-text/docs/reference/rest/v1/RecognitionConfig)、[OpenAI](https://developers.openai.com/api/reference/resources/audio/subresources/transcriptions/methods/create)、[Groq](https://console.groq.com/docs/speech-to-text) 与 [Deepgram](https://developers.deepgram.com/docs/nova-3-language-prompting) 查阅格式和语言。自定义兼容接口按 OpenAI 转写协议发送 multipart 文件并读取 JSON 的 `text` 字段。

「云端待调用」只表示本地配置齐全。要确认账号、模型和额度可用，在「首页」右上角点「音频文件转文字…」，选一段测试音频。该操作会发给已授权的所选服务，可能产生费用。
