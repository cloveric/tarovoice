<div align="center">

**English** &nbsp; · &nbsp; [简体中文](README.zh-CN.md) &nbsp; · &nbsp; [日本語](README.ja.md)

<a href="https://github.com/cloveric/tarovoice/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/live-dark-en.webp"><source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/home/hero-banner-en.webp"><img src="docs/assets/home/live-en.webp" width="100%" alt="QingYu: hold a key, talk, and tidy text lands in a team chat"></picture></a>

# QingYu · Local voice typing for Mac and Windows

Hold a key, talk, let go. Your words land at the cursor, tidied up, whether it’s a reply, a note or a line of code. **QingYu** remembers the names you correct and can run entirely on your computer.

**New in v0.11.3** · [Every key is on Home](#whats-new).

<a href="https://github.com/cloveric/tarovoice/releases/download/v0.11.3/QingYu-v0.11.3-arm64.dmg"><img src="docs/assets/badges/download-en.svg" width="244" height="56" alt="Download for Mac · Apple silicon" /></a> &nbsp; <a href="https://github.com/cloveric/tarovoice/releases/download/v0.11.3/QingYu-v0.11.3-win-x64-setup.exe"><img src="docs/assets/badges/download-win-en.svg" width="244" height="56" alt="Download for Windows x64" /></a>

[Windows portable ZIP](https://github.com/cloveric/tarovoice/releases/download/v0.11.3/QingYu-v0.11.3-win-x64.zip) &nbsp; · &nbsp; [Mac CLI ZIP](https://github.com/cloveric/tarovoice/releases/download/v0.11.3/QingYu-CLI-v0.11.3-macos-arm64.zip) &nbsp; · &nbsp; [SHA-256](https://github.com/cloveric/tarovoice/releases/download/v0.11.3/SHA256SUMS.txt) &nbsp; · &nbsp; [Release notes](https://github.com/cloveric/tarovoice/releases/tag/v0.11.3)

Apple silicon · macOS 14+　/　Windows 10 or 11 · x64 · unsigned

<p>
  <a href="https://github.com/cloveric/tarovoice/releases/tag/v0.11.3"><img src="docs/assets/badges/tag.svg" height="22" alt="QingYu v0.11.3" /></a>
  <a href="https://github.com/cloveric/tarovoice/releases/latest"><img src="docs/assets/badges/mac.svg" height="22" alt="macOS 14+" /></a>
  <a href="https://github.com/cloveric/tarovoice/releases/latest"><img src="docs/assets/badges/windows.svg" height="22" alt="Windows 10 / 11" /></a>
  <a href="https://github.com/cloveric/tarovoice/releases/tag/v0.11.3"><img src="docs/assets/badges/verified-en.svg" height="22" alt="Apple notarized" /></a>
  <a href="LICENSE"><img src="docs/assets/badges/license.svg" height="22" alt="Apache 2.0" /></a>
</p>

[What’s new](#whats-new) · [Get started](#get-started) · [Shortcuts](#shortcuts-and-insertion) · [Engines](#pick-an-engine) · [Teach a spelling](#teach-a-spelling) · [AI polish](#ai-polish) · [Extras](#everyday-extras) · [Privacy](#data-and-privacy) · [Build](#build)

</div>

<p align="center">
  <a href="#shortcuts-and-insertion"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-dictate-dark-en.webp"><img src="docs/assets/home/card-dictate-en.webp" width="49%" alt="Hold a key, talk, done. Words land at your cursor, and you choose the key and how it works."></picture></a>
  <a href="#pick-an-engine"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-live-dark-en.webp"><img src="docs/assets/home/card-live-en.webp" width="49%" alt="Read along as you speak. With X-ASR, Chinese and English appear as you talk."></picture></a>
  <a href="#teach-a-spelling"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-learn-dark-en.webp"><img src="docs/assets/home/card-learn-en.webp" width="49%" alt="Fix it once and it sticks. Correct Prya to Priya where you type, and QingYu writes it your way next time."></picture></a>
  <a href="#ai-polish"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-polish-dark-en.webp"><img src="docs/assets/home/card-polish-en.webp" width="49%" alt="From spoken to ready to send. Fillers go, only your final word stays, and there are three levels."></picture></a>
  <a href="#shortcuts-and-insertion"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-tone-dark-en.webp"><img src="docs/assets/home/card-tone-en.webp" width="49%" alt="Another tone, another language. Give tone, translation or both a key each. Seven tones, four languages."></picture></a>
  <a href="#pick-an-engine"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-local-dark-en.webp"><img src="docs/assets/home/card-local-en.webp" width="49%" alt="Your voice stays on your computer. Four local models work offline, and there are eight API options."></picture></a>
  <a href="#ai-polish"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-language-dark-en.webp"><img src="docs/assets/home/card-language-en.webp" width="49%" alt="Written in the language you spoke. Mix English, Chinese and Japanese, and AI polish keeps each one as you said it."></picture></a>
  <a href="#everyday-extras"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-history-dark-en.webp"><img src="docs/assets/home/card-history-en.webp" width="49%" alt="Nothing you say gets lost. Retry a recording for 7 days after a lost microphone, sleep or a crash."></picture></a>
</p>

## What’s new

QingYu has been rebuilt inside and out between 0.9 and 0.11, on Mac and Windows together.

| | Before | Now |
| --- | --- | --- |
| **Look** | Four color themes | A glass pearl in eight colors, light or dark, and a phoenix icon to match |
| **While you speak** | A slim bar | A large pearl floats on the desktop and moves with your voice. Click to finish, drag to move |
| **Shortcuts** | One dictation key | A key each for dictation, tone, translation, and translation with tone, all set on Home. Add more if you like |
| **Learning** | Edit the entry in History | Correct the word once, right where you type |
| **Names that sound alike** | Sound only | Also checks the text in the current window, on your device. You can turn it off |
| **Local models** | Three | Plus Paraformer, which needs little memory and suits older computers |
| **Settings** | Pages full of explanations | One thing per row: the name on the left, the switch on the right |

[Full changelog](CHANGELOG.md) (in Chinese)

## Get started

1. **Choose your speech engine.** If TaroBird already runs a compatible service, click **Check again**. Otherwise, pick **SenseVoice**, **Paraformer**, **X-ASR** or **Qwen3-ASR** in setup. **Copy AI prompt** gives your local assistant instructions for installing and testing it. Models and runtimes are separate downloads. [Manual setup](docs/LOCAL_ASR.md)
2. **Allow the microphone.** On Mac, enable Accessibility to paste into other apps. Put the cursor in a text field. Press <kbd>Option</kbd> + <kbd>Space</kbd> on Mac or <kbd>Alt</kbd> + <kbd>Space</kbd> on Windows. Speak, then press the same shortcut to finish.
3. **Keep typing.** Auto-insert is on for new installs. For a final look before pasting, turn it off in the floating panel. Drag the panel away from the text and it will stay there for this session.

**Technical terms come out right.** These spelling fixes run on your computer, without a model or a network.

| Before | After |
| --- | --- |
| Please send the Git Hub link and the A P I docs. | Please send the **GitHub** link and the **API** docs. |

## A pearl that glows with your voice

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/pearls-dark-en.webp"><img src="docs/assets/home/pearls-en.webp" width="100%" alt="Eight glass pearls in a row, from dawn to smoky crystal"></picture>

Click the pearl on Home and talk. Your words stay there until you copy them. In any other app, press your shortcut and a large pearl floats up on the desktop and glows with your voice. Pick its color under **Theme**, and the window takes on that color. For something slimmer, choose **Small pearl in a bar**.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/platforms-dark-en.webp"><img src="docs/assets/home/platforms-en.webp" width="100%" alt="Keys &amp; Translation on a Mac next to the Theme page on Windows"></picture>

<details>
<summary><b>See every page</b></summary>
<br>
<p align="center">
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/home-dark-en.webp"><img src="docs/assets/pages/home-en.webp" width="49%" alt="Home"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/shortcuts-dark-en.webp"><img src="docs/assets/pages/shortcuts-en.webp" width="49%" alt="Keys &amp; Translation"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/learning-dark-en.webp"><img src="docs/assets/pages/learning-en.webp" width="49%" alt="Learning &amp; Words"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/modes-dark-en.webp"><img src="docs/assets/pages/modes-en.webp" width="49%" alt="Writing Modes"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/engines-dark-en.webp"><img src="docs/assets/pages/engines-en.webp" width="49%" alt="Speech &amp; Style"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/theme-dark-en.webp"><img src="docs/assets/pages/theme-en.webp" width="49%" alt="Theme"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/history-dark-en.webp"><img src="docs/assets/pages/history-en.webp" width="49%" alt="History"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/privacy-dark-en.webp"><img src="docs/assets/pages/privacy-en.webp" width="49%" alt="Permissions"></picture>
</p>
</details>

## Shortcuts and insertion

| Key | What you get | Default |
| --- | --- | --- |
| **Dictation key** | What you said, tidied up | <kbd>⌥</kbd> + <kbd>Space</kbd>, on Windows <kbd>Alt</kbd> + <kbd>Space</kbd> |
| **Cancel key** | Stops, and nothing is typed | <kbd>Esc</kbd> |
| **Tone key** | The same thing in a warm, formal or other voice | Record your own |
| **Translation key** | English, Chinese, Japanese or Korean | Record your own |
| **Translate + tone key** | The translation, already in that tone | Record your own |

They all live under **Keys & Translation**. Click a key to change it. Single keys and chords both work, with **Hold to talk** or **Toggle**, and you can record left or right Control by itself. Prefer a preset? Hold **right Option** on Mac or **right Alt** on Windows, or double-tap **right Ctrl** to start and again to stop. Switching back to a preset keeps your custom key.

**Changed your mind halfway?** Press the cancel key, even while still holding the talk key or waiting for text. It is only active while dictating.

**Your usual key still types what you said.** Add as many tone and translation keys as you need under **More shortcuts**. You can also pick a language and a tone in the quick panel, which opens from the widget, the Mac menu bar or the Windows tray. Your usual key then follows them until you turn them off.

Tone and translation use the service you set up for AI polish, even if polish itself is off. If it fails, the floating bar shows the original text for you to retry or copy, and nothing is typed. They are unavailable in private apps.

QingYu stays quiet once the text is in. To see when it has sent the paste shortcut, turn on **Keys & Translation → Show a note after inserting**. If a terminal didn’t receive the text, use the copy icon on that note, or copy it from the widget’s panel or History, and paste manually. Windows users can choose **Ctrl+V**, **Ctrl+Shift+V** or **Shift+Insert** for [supported terminal and remote clients](windows/README.md). QingYu adds no Enter keystroke.

## Pick an engine

For Japanese, choose SenseVoice or Qwen3-ASR. For a bilingual chat in Chinese and English, X-ASR can show a live draft. For Chinese or an older computer, try Paraformer. SenseVoice, Paraformer and X-ASR all work best with AI polish. Each local engine needs a separate model and service.

| What you want | What to choose | How to connect |
| --- | --- | --- |
| Lightweight CPU dictation | [SenseVoice · Lite](docs/LOCAL_ASR.md#sensevoice) | Dedicated local service on `18413`. Can run alongside Qwen. |
| Mostly Chinese, or an older computer | [Paraformer](docs/LOCAL_ASR.md#paraformer) | Uses less than half the memory of SenseVoice. Mainly Chinese, with no punctuation, so we strongly recommend AI polish. Uses port `18415` by default. |
| Streaming in Chinese and English | [X-ASR](docs/LOCAL_ASR.md#x-asr) | Optional live preview at the caret. Uses port `18414` by default. No Japanese recognition. |
| Reuse a TaroBird installation | [Qwen3-ASR](docs/LOCAL_ASR.md) | The default checks `8412` for a compatible service. QingYu’s optional local Qwen worker uses `18412`. |
| Use an API key | [Eight API options](docs/PROVIDERS.md) | Alibaba Qwen, Doubao, Gemini, Google Cloud STT, OpenAI, Groq, Deepgram or a compatible endpoint. Provider fees may apply. |

**Speech & Style → Local ASR** stays available after setup. A SenseVoice service already running on `8412` can be shared. Interface language and speech language are independent. The interface supports English, Chinese and Japanese. Speech languages depend on the model.

**Read along as you speak.** Choose **X-ASR** and enable **Live preview in the text field**. Mac shows a floating draft near the cursor or in the recording bar. Windows can update supported fields directly. Press <kbd>Esc</kbd> during recording to cancel.

[Set up X-ASR](docs/LOCAL_ASR.md#x-asr) · If live preview already works, keep your service and model. For older services without previews, [update the worker](scripts/xasr-worker.cjs) and restart it.

## Teach a spelling

**Did the recognizer miss it, or did polishing change it?**

Open **History → Edit** to compare what the model heard with what was inserted. Change `HY` to `AGY` and save. Detected corrections are already selected, so uncheck only the ones you want to skip. `WHY` stays intact.

A one-character change can use the words around it. You can also reopen a saved edit, add a missed term or undo the learning while keeping the revised text. Existing messages stay unchanged. You can also simply correct the word in the text field you are typing in.

If an earlier version learned a name in two pieces, reopen that edit, leave the full name checked and click **Add to dictionary**. QingYu can merge the two matching fragments even if the full name is already in your dictionary. **Undo learning** restores the entries and keeps your edited text.

**Two names that sound alike?** In **Learning & Words**, check that **Fix words that sound alike** and **Use window context** are both on. If both 林辰宇 and 林晨雨 are in your dictionary, a mention in the current draft can help QingYu choose the spelling. It uses only what is ready when you stop speaking.

## AI polish

Local formatting works on its own. SenseVoice is a good choice for quick replies. For longer thoughts, try **AI polish** to fix punctuation and catch errors in context. It adds a model round trip. Once enabled, it runs on every eligible utterance by default. Existing length and duration preferences stay in place. Pick **Light Faithful**, **Natural Polish** or **Concise Summary** and add a tone or custom instruction if you want one.

AI polish uses the returned wording even for a substantial rewrite. You can still review the original. If the model unexpectedly translates the text, the original language takes priority.

- **On your device** · Ollama, LM Studio, llama.cpp or MLX.
- **With your own key** · DeepSeek, Qwen, Doubao, Gemini, OpenAI, Groq or your own compatible server.
- **When a response takes too long** · Keep the locally formatted text. If a late revision is available, you can choose to apply it.

## Everyday extras

**Nothing gets lost.** Start the next dictation while the last one is processing. After a disconnected microphone, sleep or a crash, retry the recording for up to 7 days. Recordings from private apps are not kept.

- **Dictionary** · Add names and project terms, search by spelling or pinyin, and import or export the list as JSON.
- **Scenes** · Chat, code, email and notes each get their own formatting. QingYu can pick one from the app you are using.
- **Punctuation** · Standard, spaces instead of commas, or nothing at all.
- **Predictions** · Tap a suggestion to finish a common phrase. You can add your own.
- **Floating button and menu bar** · Start dictating, switch modes or copy a recent result without opening the main window.
- **In-app updates** · QingYu checks GitHub Releases and verifies the download before installing.

## Data and privacy

- **Audio** stays on your device with a local engine. Cloud transcription needs consent for each provider. Recognition requests omit your personal dictionary.
- **Text** can go to a separate service when you enable online AI polish. Spelling hints repeat at most ten matching terms already in the corrected transcript, and at most eight dictionary entries that sound like a word in it. Choose a local model for offline polish.
- **Window context** is on by default unless you have a saved preference. During dictation the desktop app can match text before the caret, the window title and visible messages above the text field against your dictionary. These matches stay on this device and don't enter the recognition or polish request. Apps that expose no such text work as before.
- **Your corrections.** To see which word you replaced, QingYu reads the text field for about a minute after inserting text, up to three while you keep editing. The comparison stays in memory on your computer. Only the misheard word and its correction are saved. With AI polish on, just the words you changed go to that service, which decides whether they are worth remembering. Password fields and private apps are never read. Turn it off in **Learning & Words**.
- **Private apps** use local recognition and formatting, skip history and ask before insertion. Keys can live in the system credential store, the current session or environment variables. [Data handling](SECURITY.md)

## Build

<a href="https://github.com/cloveric/tarovoice/actions/workflows/ci.yml"><img src="https://github.com/cloveric/tarovoice/actions/workflows/ci.yml/badge.svg?branch=main" height="22" alt="Mac CI" /></a> <a href="https://github.com/cloveric/tarovoice/actions/workflows/windows-ci.yml"><img src="https://github.com/cloveric/tarovoice/actions/workflows/windows-ci.yml/badge.svg?branch=main" height="22" alt="Windows CI" /></a>

The Mac app uses SwiftUI and AppKit with no third-party Swift packages. The [Windows app](windows/README.md) uses Rust and egui. Check out the [source](https://github.com/cloveric/tarovoice) and run the relevant commands from the project root.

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

[Developer guide](docs/DEVELOPMENT.md) · [Architecture](docs/DESIGN.md) · [Evaluation](eval/README.md) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md)

## Thanks

Thank you to the [**LINUX DO community**](https://linux.do/) for trying QingYu in real workflows and sharing feedback on local models, terminal input and shortcuts.

Part of TaroBird · [Apache 2.0](LICENSE) · [Notices](NOTICE) · [Report a problem](https://github.com/cloveric/tarovoice/issues)
