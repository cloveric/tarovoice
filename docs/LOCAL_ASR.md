# 本机语音识别

在欢迎页或「识别与润色 → 本机识别」选择引擎。默认沿用 Qwen3-ASR。平时说中文、想省内存或电脑较旧时，可选 [Paraformer](#paraformer)。需要中英流式听写时，可选 [X-ASR](#x-asr)。需要在 CPU 上运行轻量模型时，可选 [SenseVoice](#sensevoice)。这三个模型都建议同时开启 AI 润色。切换只修改清语连接的本机地址，原来的服务和模型都会保留。

服务就绪后，展开「服务与安装」可查看实际模型、端口和安装指南。未连接时，安装步骤会直接显示，地址可在「服务地址」中修改。使用自定义地址时，点「恢复默认地址」可回到预设选择。

## 在 Mac 上使用本机千问

使用 TaroBird 的用户请升级到清语独立版 v0.5.1 或更新版本。在「识别与润色 → 本机识别」点「重新检测」。看到「共用 TaroBird」或「本机千问已就绪」时，**直接开始听写，无需改端口、重复安装或开启常驻**。

- **先装 TaroBird**　确认 TaroBird 的本机千问服务已启动。清语会连接同一台 Mac 上的 8412 服务。
- **先装清语**　清语常驻只监听 18412，TaroBird 可正常启动自己的 8412 服务。它就绪后，清语优先把新听写交给它，后台处理完已接收的任务后释放清语自己的模型。切换期间内存占用可能短暂升高。TaroBird 本身无需连接 18412。
- **从 v0.5.0 升级**　如开启过清语常驻，更新应用后可在空闲时重新登录 Mac，让已在运行的旧后台进程也切换到新版。已有 TaroBird 服务时，清语前台可直接复用它。

## 先看清语显示什么

在欢迎页或「识别与润色」选「本机识别 → Qwen3-ASR」。停留在设置页时清语会定期检测，也可以手动刷新。

| 当前状态 | 下一步 |
| --- | --- |
| 本机千问已就绪 | 正在复用已有的服务。该服务仍由原来的应用管理 |
| 正在加载模型、服务未响应 | 等待加载或当前任务结束。一次超时不会触发第二份模型加载 |
| 设置本机千问 | 点「复制安装提示词」，粘给可以操作这台 Mac 的 AI 助手，或按下文手动准备环境和模型 |
| 已找到千问模型 | 只需补齐运行环境，已有模型可以复用 |
| 本机千问已安装 | 已发现运行环境和模型文件。点「开启常驻」，等显示「本机千问常驻中」再试说一句 |
| 允许清语在后台运行 | 点「前往登录项」，按 macOS 提示允许清语后台运行，再回清语检测 |
| 端口冲突、服务待确认 | 查看下方冲突处理说明，保留原来的进程和数据 |
| 模型加载失败 | 核对模型文件、Python 依赖和文件夹权限。再试「关闭清语常驻」和「开启常驻」 |

## 给 AI 助手的配置步骤

目标是在 Apple Silicon Mac 上使用 Qwen3-ASR-0.6B。先看现状，再决定是否需要安装。说明需要下载的内容、磁盘和内存占用，尊重用户对安装、联网、登录项和文件位置的选择。清语本身不会自动下载依赖和模型。

### 1. 优先复用已有服务

默认地址是清语与现有 TaroBird 服务的约定。其他千问工具可能使用不同端口或协议。

~~~bash
curl --noproxy '*' -fsS --max-time 5 http://127.0.0.1:8412/health
~~~

- 如果已返回成功和千问 ASR 或 SenseVoice 模型名，直接做第 4 步。若返回纯文本 `ok`，再查 `curl --noproxy '*' -fsS --max-time 5 http://127.0.0.1:8412/status`。返回 `service=tarobot-qwen3-asr`、`format=1`，且服务就绪时，也直接做第 4 步。不要公开完整状态或安装标识。
- v0.5.0 会将纯文本 `ok` 误报为端口冲突。新版显示「服务待确认」时，检查 TaroBird 的本机语音服务版本和地址。只有 `ok` 且没有状态接口的旧服务无法自动确认身份。
- 如果正在加载、超时或出现冲突，先向用户说明。不要抢占端口、终止进程或改动原服务。已有兼容服务在其他端口时，在「识别与润色 → 本机识别」展开「服务地址」（已连接时为「服务与安装」），填写基础地址，再点「重新检测」。不要附加 /health 或 /transcribe。
- 若已开启清语常驻，可用同一命令检查 18412。清语自己的服务带有 service 字段 qingyu-local-v1。该端口被其他服务占用时清语会提示，不会接管。
- 没有兼容服务时再做下面的步骤。旧版 v0.4.1 及更早版本可先升级独立版。只下载权重或单独运行另一套上传协议的 serve 命令，无法完成本机接入。

### 2. 只补齐缺少的文件

使用 Apple Silicon 原生 Python 和 [mlx-qwen3-asr](https://pypi.org/project/mlx-qwen3-asr/) 支持的 Python 版本。推荐目录为当前用户的应用支持目录。清语也识别旧指南中 ~/qwen3-asr-server/.venv 下的环境。已有可用环境时跳过安装，避免覆盖其他工具的环境。

~~~bash
ROOT="$HOME/Library/Application Support/QingYuIME/LocalASR"
mkdir -p "$ROOT"
# 仅在需要新环境时执行
python3 -m venv "$ROOT/.venv"
"$ROOT/.venv/bin/python3" -m pip install mlx-qwen3-asr
"$ROOT/.venv/bin/python3" -I -c 'from mlx_qwen3_asr import Session'
~~~

在 [Qwen 官方模型文件页](https://huggingface.co/Qwen/Qwen3-ASR-0.6B/tree/main) 获取完整模型，包含配置、分词器和权重。已有模型可点「选择模型文件夹」指定原目录，无需复制。清语也会检查默认 Hugging Face 快照、ModelScope 模型目录以及旧指南目录。模型文件约 1.7 GB，常驻时会占用额外的统一内存。

仅在没有现成模型且用户需要下载时执行以下示例。所用 Python 环境需有 huggingface_hub。

~~~bash
"$ROOT/.venv/bin/python3" -c 'from huggingface_hub import snapshot_download; import sys; snapshot_download("Qwen/Qwen3-ASR-0.6B", local_dir=sys.argv[1])' "$ROOT/model"
~~~

### 3. 回到清语开启常驻

把清语放到「应用程序」，回到「本机识别」点「重新检测」。看到「本机千问已安装」后，用户可以点「开启常驻」。清语通过 macOS 登录项管理自己的服务，无需另写启动脚本或配置终端。

清语的服务只监听 127.0.0.1 的 18412 端口。登录后启动，异常退出后由系统重新启动。已有 8412 服务可用时优先复用，清语的后台进程只待命。已有服务恢复后，清语会在处理完当前任务后释放自己的模型。退出清语不会关闭常驻。在「识别与润色 → 本机识别」点「关闭清语常驻」可停用自己的登录项，保留模型文件和其他程序的服务。切换在线引擎不会删除该登录项。

### 4. 用合成音验收

在空的可写目录执行以下命令。复用 TaroBird 用 8412，清语常驻用 18412，其他兼容服务按实际地址填写。核对模型名称、识别原文和清语界面状态。预期为「明天下午三点开会」或含义相同的数字写法。结束后告知用户正在使用哪项服务、模型位置及如何关闭常驻。

~~~bash
BASE=http://127.0.0.1:8412
say -v Tingting -o qingyu-check.aiff "明天下午三点开会"
afconvert -f WAVE -d LEI16@16000 -c 1 qingyu-check.aiff qingyu-check.wav
curl --noproxy '*' -fsS "$BASE/health"
python3 -c 'import json, pathlib; print(json.dumps({"path": str(pathlib.Path("qingyu-check.wav").resolve())}))' | \
  curl --noproxy '*' -fsS -H 'Content-Type: application/json' --data-binary @- "$BASE/transcribe"
~~~

## SenseVoice

Mac 和 Windows 都可以连接已有的 SenseVoice 服务。共享端口 `8412` 返回 `{"ok":true,"model":"SenseVoiceSmall-int8"}` 时，清语会显示 SenseVoice 并复用它，无需启动第二份模型。想同时保留千问，可让两个服务分别监听 `8412` 和 `18413`。

### 请 AI 助手配置 SenseVoice

在欢迎页或「识别与润色 → 本机识别」选「SenseVoice」，点「复制安装提示词」，发给能操作这台电脑的 AI 助手。**复制只生成文字**。已经运行的服务也能在「服务与安装」里再次复制提示词。助手请按本节配置 SenseVoice，跳过上面的千问安装步骤。

1. **先检测。** 检查本机 `18413` 和共享的 `8412`（GET `/health`）。服务就绪且模型名包含 SenseVoice 时直接复用。若复用的是 `8412`，请在清语选「Qwen3-ASR」对应的共享地址（8412），看到「共享服务 · 8412」及 SenseVoice 模型名即可。千问占用 `8412` 或 `18412` 不影响 SenseVoice。服务正在加载时等它就绪。
2. **配置端口。** 没有可复用的服务时，按下一节补齐缺少的文件，启动 `127.0.0.1:18413`。若该端口已被其他程序使用，先说明情况，保留原进程，另选空闲回环端口。告诉用户在本机识别设置中填入完整基础地址并重新检测。无需云端密钥。
3. **按需常驻。** 保存可重复使用的启动脚本，记录运行时、服务脚本、模型目录的绝对路径和端口。用户需要登录后自动启动时，Mac 可用当前用户的 LaunchAgent，并把 `ProcessType` 设为 `Interactive`（[原因](#mac-登录启动项的优先级)），Windows 可用当前用户的登录任务。复用现成服务时沿用它原有的启动方式。手动运行和登录启动二选一，避免同一服务启动两次。清语内的千问常驻开关不管理 SenseVoice。
4. **验收。** 在实际端口确认 `/health` 返回 `ok=true` 及 SenseVoice 模型名，再用一条本机合成的 16 kHz 单声道 PCM16 WAV 测试 `POST /transcribe`。Mac 可用上文的验收命令并把 `BASE` 改为实际地址。Windows 可用系统语音合成和下方示例。核对识别文本与清语的「SenseVoice 已就绪」状态。若配置了常驻，验证由登录任务启动后也能识别。最后告知实际端口、模型位置、启动方式和停用方法。

Windows PowerShell 示例，使用系统现有语音合成一句话。可按本机语音包语言调整句子。

~~~powershell
Add-Type -AssemblyName System.Speech
$base = 'http://127.0.0.1:18413'
$wav = Join-Path ([IO.Path]::GetTempPath()) ("qingyu-" + [guid]::NewGuid() + ".wav")
$voice = New-Object System.Speech.Synthesis.SpeechSynthesizer
try {
    $format = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(16000,
        [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,
        [System.Speech.AudioFormat.AudioChannel]::Mono)
    $voice.SetOutputToWaveFile($wav, $format)
    $voice.Speak("Of course it can.")
    $voice.SetOutputToNull()
    Invoke-RestMethod "$base/health"
    $body = [Text.Encoding]::UTF8.GetBytes((@{ path = $wav } | ConvertTo-Json -Compress))
    Invoke-RestMethod "$base/transcribe" -Method Post -ContentType 'application/json' -Body $body
} finally {
    $voice.Dispose()
    Remove-Item -LiteralPath $wav -ErrorAction SilentlyContinue
}
~~~

### Mac 登录启动项的优先级

自己写 LaunchAgent 启动识别服务时，加上下面两行。

~~~xml
<key>ProcessType</key>
<string>Interactive</string>
~~~

不写或写成 `Background`、`Adaptive` 时，macOS 会限制后台进程的处理器和磁盘使用，识别会明显变慢。在一台 Apple Silicon Mac 上用千问识别 3 秒和 14 秒的录音，`Background` 分别用了 1.5 秒和 3.3 秒，`Interactive` 为 0.5 秒和 1.7 秒，识别文字相同。

改完后先用 `launchctl bootout gui/$(id -u)/服务名` 停止旧任务，再用 `launchctl bootstrap gui/$(id -u) 启动项路径` 重新加载。清语自带的千问常驻已经这样设置。更新应用后请关闭再开启一次常驻，或重新登录 Mac，让正在运行的旧进程换成新设置。

### 在本机启动可选服务

仓库附带 [SenseVoice 示例服务](../scripts/sensevoice-worker.cjs)，按 CPU 核数自动使用 2 至 6 个线程，支持清语录制的 16 kHz 单声道 PCM16 WAV。应用本身无需 Node.js。运行这个示例需要 Node.js 和当前环境可加载的 `sherpa-onnx-node`（实测 1.13.8）。模型与运行环境需另备。

1. 从 [SenseVoiceSmall ONNX 模型目录](https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/tree/2365baeacb507f821a0c8120fcee3d484dba7a07) 取 `model.int8.onnx` 和 `tokens.txt`，放在仓库的 `data/models/sensevoice-int8/`。两个文件合计约 228 MiB。
2. 在仓库根目录运行 `node scripts/sensevoice-worker.cjs`。如已下载到别处，可用 `node scripts/sensevoice-worker.cjs "模型目录" 18413`。看到 `SenseVoice ready` 后保持终端运行。端口已被占用时，先确认是否已有兼容服务。
3. 在「本机识别」选择「SenseVoice」，点「重新检测」。显示「SenseVoice 已就绪」后，在首页点珠说一句就能验证。若用其他端口，在本机识别设置中填入对应地址。
4. 手动启动时请保持服务运行。需要停止时按 Ctrl+C，模型会留在原处。它不会随清语自动启动。要继续用千问，切回 Qwen3-ASR 即可。

用同一批合成音做对比时，给 `eval/run_eval.py` 传入 `--base-url http://127.0.0.1:18413`。脚本会对所选端口的进程采样。数字写法不同也可能影响得分，例如「一千二百」与「1200」，请结合逐条输出判断。

## Paraformer

Paraformer 小模型出字快、占内存少，较旧或内存较小的电脑也能用，Mac 和 Windows 都支持，与清语手机版的 Paraformer 是同一个模型。以中文为主，能认基础英文，**不支持日语和粤语，也不加标点**。

**强烈建议同时开启 AI 润色**，由它补标点、断句和纠错。在「识别与润色 → AI 润色」设置。电脑内存较小时，在线润色比在本机再运行一个大模型更合适。常说日语、粤语请选其他引擎，中英混说较多时可选 X-ASR。

| 在一台 M5 Pro 的 Mac 上实测 | Paraformer | SenseVoice |
| --- | --- | --- |
| 模型文件 | 约 82 MB | 约 239 MB |
| 加载后多占的内存 | 约 0.3 GB | 约 0.8 GB |
| 识别 3 秒的话 | 约 0.02 秒 | 约 0.04 秒 |
| 识别 13 秒的话 | 约 0.07 秒 | 约 0.15 秒 |
| 240 句真人录音的错误率 | 6.9% | 6.0% |
| 其中中英混说的错误率 | 12.7% | 12.0% |

旧电脑会慢一些，两者的差距也会更明显。

### 配置与验收

在欢迎页或「识别与润色 → 本机识别」选「Paraformer」，点「复制安装提示词」后可把文字交给本机 AI 助手。助手只需执行本节，跳过千问、SenseVoice 和 X-ASR 的安装步骤。

1. **先复用。** 检测 `http://127.0.0.1:18415/health`。兼容服务返回 `ok=true`，模型名包含 Paraformer。端口被其他程序占用时，先告知用户，保留原服务，另选空闲的回环端口，并在本机识别设置中填入对应地址。共享端口 `8412` 上已有 Paraformer 时，也可直接选共享地址。
2. **准备模型。** 下载 [Paraformer 中文小模型](https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-paraformer-zh-small-2024-03-09.tar.bz2)，压缩包约 74 MB，SHA-256 为 `da92b3db5218c5be53aad53e57d1b6e63e7fc98a0e054fbdd6dbe18e9c6b1450`。解压后选择直接包含 `model.int8.onnx` 和 `tokens.txt` 的目录。
3. **启动服务。** 与 SenseVoice 共用[同一个服务脚本](../scripts/sensevoice-worker.cjs)，需要 Node.js 和当前环境可加载的 `sherpa-onnx-node`（实测 1.13.8）。在仓库根目录执行 `node scripts/sensevoice-worker.cjs "模型目录" 18415 paraformer`，看到 `Paraformer ready` 后保持终端运行，按 Ctrl+C 停止。需要登录后常驻时，Mac 用当前用户的 LaunchAgent（[设置优先级](#mac-登录启动项的优先级)），Windows 用当前用户的登录任务，使用绝对路径并保留运行时所需的模块搜索路径。清语自带的千问常驻开关不管理 Paraformer。
4. **验收。** 点「重新检测」，确认显示 Paraformer。用一条普通话合成音测试 `POST /transcribe`，做法同上文。再试一段 30 秒以上的录音，核对中间没有漏句。最后告知实际端口、模型位置、启动方式和停用方法。

服务脚本最多使用 4 个线程，再多只会多占处理器，不会更快。一次听太长时，这个模型会漏掉整句。40 秒的朗读整段识别，错误率达到 72%。脚本会在 10 至 15 秒之间最安静的地方切开，错误率回到 5% 左右。自己写服务时请照此处理，并在最后一段后面补 0.4 秒静音，避免丢掉尾字。

## X-ASR

X-ASR 480 ms INT8 支持中文、英文和中英混说，**暂不支持日语**。需要日语听写时请选择 SenseVoice 或 Qwen3-ASR。切换引擎不改变界面语言和润色设置。录音时本机服务会提前处理已经写入的音频。松手后，清语把完整结果交给原有词库和润色流程，最后只上屏一次。

**想边说边写？** 在「识别与润色 → 本机识别 → X-ASR」打开「在输入框实时预览」，下一次录音生效。开关默认关闭，只在使用 X-ASR 时显示。切换引擎会保留偏好。

**Mac** 在光标旁浮动显示识别结果，无法定位光标时显示在录音浮窗。录音时输入框内容不变。取消时预览消失，说完后按上屏设置处理定稿。

**Windows** 开启直接上屏后，在支持的输入框中放好光标，听写草稿会直接写进该输入框，识别过程中可以自动修正。在首页点珠说话时，草稿显示在珠的下面。说完后才进行词库纠正和可选的 AI 润色，定稿替换原草稿。录音时取消会尝试撤回仍在原位置的草稿。若移动光标、手动修改或切换窗口，清语会停止更新，草稿可能保留，请核对后再继续。选中了文字、使用候选模式或遇到不支持的输入框时，仍在结束后按原设置处理。

如果清语提示更新本机服务，只需用本版的 [xasr-worker.cjs](../scripts/xasr-worker.cjs) 更新并重启自己的 X-ASR 服务，保留模型和端口，点「重新检测」。如果正在共用其他应用管理的服务，请由服务维护者更新。旧服务仍支持听写和最终上屏。

### 配置与验收

在欢迎页或「识别与润色 → 本机识别」选「X-ASR」。点「复制安装提示词」后可把文字交给本机 AI 助手。助手只需执行本节，跳过千问和 SenseVoice 的安装步骤。

1. **先复用。** 检测 `http://127.0.0.1:18414/health`。兼容服务返回 `{"ok":true,"service":"qingyu-xasr-v1","model":"X-ASR-zh-en-480ms-int8"}`。支持实时预览的版本还会返回 `"preview":"ndjson-v1"`。如果用户需要预览且缺少这个字段，先确认服务由谁管理，更新相应脚本后再验收。若端口被其他程序占用，先告知用户，保留原服务。可以另选空闲端口，在本机识别设置中填入对应的回环地址。已有兼容 X-ASR 服务在共享端口 `8412` 时，也可直接选共享地址。
2. **准备模型。** 复用已有 [X-ASR 480 ms 中英标点 INT8 模型](https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-x-asr-480ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05.tar.bz2)。需要下载时，压缩包 SHA-256 为 `fa5f63d618e5a01526e275a358bb7772e403f84808a4769fba52cffd8160bf74`。解压后选择直接包含 `encoder.int8.onnx`、`decoder.onnx`、`joiner.int8.onnx`、`tokens.txt` 的目录。
3. **启动服务。** [本机服务脚本](../scripts/xasr-worker.cjs) 需要 Node.js 和可加载 `OnlineRecognizer` 的 `sherpa-onnx-node`（实测 1.13.8）。模型和运行时单独准备。在仓库根目录执行 `node scripts/xasr-worker.cjs "模型目录" 18414`。服务只监听本机，手动启动时保持终端运行，按 Ctrl+C 停止。需要登录后常驻时，可用当前用户的 macOS LaunchAgent（[设置优先级](#mac-登录启动项的优先级)）或 Windows 登录任务启动同一个脚本，使用绝对路径并保留运行时所需的模块搜索路径。先停止手动启动的副本。清语自带的千问常驻开关不管理 X-ASR。
4. **验收。** 点「重新检测」，确认显示 X-ASR。已连接时可展开「服务与安装」核对实际端口。用中英文合成 WAV 听写，核对句尾、取消后重录以及重复提交。若配置了常驻，重新启动该任务再验收一次，告诉用户服务位置和停用方式。

Mac 和 Windows 的 CLI 可临时指定本机预设，Windows 上使用 `qingyu-cli.exe`。参数 `--local-engine qwen|sensevoice|paraformer|xasr` 仅影响本次 `health` 或 `transcribe`，不更改桌面端配置。Paraformer 预设对应 18415，X-ASR 预设对应 18414。

~~~sh
qingyu-cli providers --json
qingyu-cli health --local-engine xasr --json
qingyu-cli transcribe "sample.wav" --local-engine xasr --json
~~~

### 流式接口

桌面端为每次录音创建独立的 16 kHz 单声道 PCM16 WAV。可选的 `POST /stream/start` 和最终的 `POST /transcribe` 都接收同一份 JSON，包含本机 WAV 的绝对路径。服务按文件增量读取，取消时随临时文件删除丢弃会话。结束时立即送入 2 秒零值采样并结束输入，避免丢掉尾字，不需要额外等待 2 秒。未提前读到音频、服务重启或重新识别时，仍可直接提交完整 WAV。返回头 `X-ASR-Streamed-Samples` 表示提前处理的采样数，普通文件转写为 0。

启用预览后，桌面端确认服务具备预览能力，再给 `/stream/start` 请求加上 `Accept: application/x-ndjson`。返回 HTTP 200 后每行是一份最新预览，如 `{"text":"实机测试"}`，服务只返回末尾 96 个字符，桌面端根据相邻结果的重叠部分保留前文。关闭预览或使用旧服务时仍走 HTTP 202 的单次响应。预览中断不影响 `/transcribe`，CLI 继续只返回最终结果。

用 `node eval/test_xasr.cjs` 可离线验证接口。用 `node eval/test_xasr.cjs "模型目录" "sample.wav"` 可对比真实模型流式和完整文件结果，测试样本使用标准 44 字节文件头的 16 kHz 单声道 PCM16 合成语音。

## 已有服务的接口约定

- TaroBird 内置服务的 GET /health 返回 HTTP 200 和纯文本 `ok`。清语再读同一服务的 GET /status，检查 JSON 中的服务标识、协议版本和运行状态。重启中、请求超时或暂时繁忙时稍后复检。若 TaroBird 的标准登录项已登记，清语常驻会在连续两次无法连接时为它预留约 18 秒加载时间，期间一旦检测到就绪即可复用。
- 兼容其他本机服务的 GET /health 返回 HTTP 200 和 JSON，示例为 {"ok":true,"model":"Qwen3-ASR-0.6B"}。加载时返回 {"ok":false,"state":"loading"}。模型名称可用完整路径。默认共享地址支持 Qwen ASR、SenseVoice、Paraformer 和带有上述服务标识的 X-ASR，单独的 ok 标记不能证明可以听写。
- POST /transcribe 接收 application/json，请求体示例为 {"path":"/tmp/qingyu-recording.wav"}。文件是本机 WAV 绝对路径，录音格式为 16 kHz 单声道 PCM16。返回 HTTP 200 和 UTF-8 纯文本。无语音可返回空文本，或 4xx 及 empty transcript。
- 服务只绑定本机回环地址。清语不会接受本机接口的 HTTP 重定向。使用 OpenAI multipart 上传协议的服务可在「自定义兼容」中配置。
