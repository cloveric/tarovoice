<div align="center">

[English](README.md) &nbsp; · &nbsp; [简体中文](README.zh-CN.md) &nbsp; · &nbsp; **日本語**

<a href="https://github.com/cloveric/tarovoice/releases/latest"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/live-dark-ja.webp"><source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/home/hero-banner-ja.webp"><img src="docs/assets/home/live-ja.webp" width="100%" alt="清語：キーを押して話すと、整った文章がチームチャットの入力欄に入る"></picture></a>

# 清語 · Mac と Windows のための音声入力

キーを押して話し、放すだけ。返信もメモもコードも、整った文章がカーソルの位置に入ります。**清語**は直した人名や用語を覚えます。音声認識から文章の整形まで、パソコンの中で完結できます。

**v0.11.2 の更新** · [初期設定で「現在のウインドウを参照」がオンに](#最近の更新)。

<a href="https://github.com/cloveric/tarovoice/releases/download/v0.11.2/QingYu-v0.11.2-arm64.dmg"><img src="docs/assets/badges/download-ja.svg" width="244" height="56" alt="Mac 版 · Apple シリコン" /></a> &nbsp; <a href="https://github.com/cloveric/tarovoice/releases/download/v0.11.2/QingYu-v0.11.2-win-x64-setup.exe"><img src="docs/assets/badges/download-win-ja.svg" width="244" height="56" alt="Windows x64 版" /></a>

[Windows ポータブル版](https://github.com/cloveric/tarovoice/releases/download/v0.11.2/QingYu-v0.11.2-win-x64.zip) &nbsp; · &nbsp; [Mac CLI ZIP](https://github.com/cloveric/tarovoice/releases/download/v0.11.2/QingYu-CLI-v0.11.2-macos-arm64.zip) &nbsp; · &nbsp; [SHA-256](https://github.com/cloveric/tarovoice/releases/download/v0.11.2/SHA256SUMS.txt) &nbsp; · &nbsp; [リリースノート](https://github.com/cloveric/tarovoice/releases/tag/v0.11.2)

Mac 版は署名・公証済みです。Windows 版は未署名です。

<p>
  <a href="https://github.com/cloveric/tarovoice/releases/tag/v0.11.2"><img src="docs/assets/badges/tag.svg" height="22" alt="QingYu v0.11.2" /></a>
  <a href="https://github.com/cloveric/tarovoice/releases/latest"><img src="docs/assets/badges/mac.svg" height="22" alt="macOS 14+" /></a>
  <a href="https://github.com/cloveric/tarovoice/releases/latest"><img src="docs/assets/badges/windows.svg" height="22" alt="Windows 10 / 11" /></a>
  <a href="https://github.com/cloveric/tarovoice/releases/tag/v0.11.2"><img src="docs/assets/badges/verified-ja.svg" height="22" alt="Apple 公証済み" /></a>
  <a href="LICENSE"><img src="docs/assets/badges/license.svg" height="22" alt="Apache 2.0" /></a>
</p>

[最近の更新](#最近の更新) · [使い始める](#使い始める) · [ショートカット](#ショートカットと入力) · [エンジン](#エンジンを選ぶ) · [表記の学習](#表記を覚えさせる) · [AI 整形](#ai-整形) · [そのほか](#そのほかの機能) · [プライバシー](#データとプライバシー) · [ビルド](#ビルド)

</div>

<p align="center">
  <a href="#ショートカットと入力"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-dictate-dark-ja.webp"><img src="docs/assets/home/card-dictate-ja.webp" width="49%" alt="キーを押して、話すだけ。どのアプリでもカーソルの位置に入力され、キーも押し方も変えられます。"></picture></a>
  <a href="#エンジンを選ぶ"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-live-dark-ja.webp"><img src="docs/assets/home/card-live-ja.webp" width="49%" alt="話しながら、文字が見える。X-ASR なら中国語と英語をその場で表示します。"></picture></a>
  <a href="#表記を覚えさせる"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-learn-dark-ja.webp"><img src="docs/assets/home/card-learn-ja.webp" width="49%" alt="一度直せば、次から正しく。入力欄で美崎を美咲に直すと、次からは正しい書き方で入力します。"></picture></a>
  <a href="#ai-整形"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-polish-dark-ja.webp"><img src="docs/assets/home/card-polish-ja.webp" width="49%" alt="話し言葉を、送れる文章に。口ぐせを消し、言い直しは最後だけ残します。整え方は 3 段階。"></picture></a>
  <a href="#ショートカットと入力"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-tone-dark-ja.webp"><img src="docs/assets/home/card-tone-ja.webp" width="49%" alt="口調も、言語も切り替え。口調、翻訳、翻訳＋口調にそれぞれキーを。7 種類の口調と 4 言語。"></picture></a>
  <a href="#エンジンを選ぶ"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-local-dark-ja.webp"><img src="docs/assets/home/card-local-ja.webp" width="49%" alt="声は、自分のパソコンの中だけ。4 つのローカルモデルはオフラインで動き、8 種類の API も選べます。"></picture></a>
  <a href="#ai-整形"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-language-dark-ja.webp"><img src="docs/assets/home/card-language-ja.webp" width="49%" alt="話した言語のまま、文字に。日本語、英語、中国語を混ぜて話せ、AI 整形後も元の言語のままです。"></picture></a>
  <a href="#そのほかの機能"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/card-history-dark-ja.webp"><img src="docs/assets/home/card-history-ja.webp" width="49%" alt="話した言葉をなくさない。マイク切断、スリープ、強制終了のあとも、録音を 7 日間やり直せます。"></picture></a>
</p>

## 最近の更新

0.9 から 0.11 にかけて、清語は中も外も新しくなりました。Mac 版も Windows 版も同じです。

| | これまで | いま |
| --- | --- | --- |
| **見た目** | 4 つの配色 | 光るガラスの珠。8 色から選べ、ライトもダークも。アイコンも同じ色合いの鳳凰に |
| **話している間** | 細いバー | 大きな珠がデスクトップに浮かび、声に合わせて動く。クリックで終了、ドラッグで移動 |
| **ショートカット** | 音声入力キー | 音声入力、口調、翻訳、翻訳＋口調に、それぞれ専用のキー。追加もできる |
| **表記の学習** | 履歴で修正 | 入力欄で一度直すだけ |
| **同じ読みの名前** | 音だけで判断 | 現在のウインドウの文も端末内で参照する（オフにもできる） |
| **ローカルモデル** | 3 つ | 省メモリの Paraformer を追加。古いパソコンでも使える |
| **設定** | 説明の多いページ | 一行に一つ。左に名前、右にスイッチ |

[すべての変更履歴](CHANGELOG.md)（中国語）

## 使い始める

1. **音声認識エンジンを選びます。** TaroBird のサービスを使っている場合は「再検出」をクリックします。初めてなら SenseVoice、Paraformer、X-ASR、Qwen3-ASR のいずれかを選び、「AI 用手順をコピー」でお使いの AI アシスタントに設定と動作確認を依頼できます。モデルと実行環境は別途必要です。[手動での設定方法](docs/LOCAL_ASR.md)
2. **マイクの使用を許可します。** Mac でほかのアプリに入力するには、アクセシビリティの許可も必要です。入力欄にカーソルを置き、Mac は <kbd>Option</kbd> + <kbd>Space</kbd>、Windows は <kbd>Alt</kbd> + <kbd>Space</kbd> を押します。話し終えたらもう一度押します。
3. **そのまま入力を続けられます。** 初期設定では文字がカーソル位置に入ります。先に文章を確認したいときは「自動入力」をオフにしてください。フローティングバーをドラッグすると、アプリを終了するまで位置を覚えます。

**英語の専門用語も正しく書きます。** この整形は端末内で行われ、モデルも通信も使いません。

| 入力 | 整形後 |
| --- | --- |
| Git Hub の A P I ドキュメントを送ってください。 | **GitHub** の **API** ドキュメントを送ってください。 |

## 声に合わせて光る珠

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/pearls-dark-ja.webp"><img src="docs/assets/home/pearls-ja.webp" width="100%" alt="一列に並んだ 8 色のガラスの珠"></picture>

ホームの珠をクリックして話すと、その場でコピーできます。ほかのアプリでショートカットを押すと、大きな珠がデスクトップに浮かび、声に合わせて光ります。色は「テーマ」で選べ、画面の色も変わります。細い表示がよければ「バーの中の小さな珠」を選んでください。

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/home/platforms-dark-ja.webp"><img src="docs/assets/home/platforms-ja.webp" width="100%" alt="Mac の「キーと翻訳」と Windows の「テーマ」"></picture>

<details>
<summary><b>すべてのページを見る</b></summary>
<br>
<p align="center">
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/home-dark-ja.webp"><img src="docs/assets/pages/home-ja.webp" width="49%" alt="ホーム"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/shortcuts-dark-ja.webp"><img src="docs/assets/pages/shortcuts-ja.webp" width="49%" alt="キーと翻訳"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/learning-dark-ja.webp"><img src="docs/assets/pages/learning-ja.webp" width="49%" alt="学習・予測と辞書"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/modes-dark-ja.webp"><img src="docs/assets/pages/modes-ja.webp" width="49%" alt="モードと書式"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/engines-dark-ja.webp"><img src="docs/assets/pages/engines-ja.webp" width="49%" alt="認識と文章整形"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/theme-dark-ja.webp"><img src="docs/assets/pages/theme-ja.webp" width="49%" alt="テーマ"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/history-dark-ja.webp"><img src="docs/assets/pages/history-ja.webp" width="49%" alt="履歴"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/pages/privacy-dark-ja.webp"><img src="docs/assets/pages/privacy-ja.webp" width="49%" alt="権限とプライバシー"></picture>
</p>
</details>

## ショートカットと入力

| キー | 話し終えると | 初期設定 |
| --- | --- | --- |
| **音声入力キー** | 話した内容を、整えて入力 | <kbd>⌥</kbd> + <kbd>Space</kbd>、Windows は <kbd>Alt</kbd> + <kbd>Space</kbd> |
| **キャンセルキー** | 中止。何も入力しない | <kbd>Esc</kbd> |
| **口調キー** | 同じ内容を、やさしい口調やフォーマルな文章で | 自分で記録 |
| **翻訳キー** | 英語、中国語、日本語、韓国語の訳文 | 自分で記録 |
| **翻訳＋口調キー** | 選んだ口調の訳文 | 自分で記録 |

すべて **キーと翻訳** で設定します。右にあるキーをクリックすれば変更できます。単独のキーも組み合わせも使え、「押して話す」か「切り替え」を選べます。左右どちらかの Control だけでも登録できます。プリセットなら、Mac は右 Option、Windows は右 Alt の長押し。右 Ctrl を 2 回押して開始し、もう一度 2 回押して終了することもできます。プリセットに戻しても、記録した設定は残ります。

**途中でやめたいときは、キャンセルキー。** 押したまま話す場合も、先にキーを離す必要はありません。文字起こし中や入力前の文章調整中でも取り消せます。

**いつものキーは今までどおりです。** 口調や翻訳のキーが足りなければ「その他のショートカット」で追加できます。ウィジェット、Mac のメニューバー、Windows のトレイから開くクイックパネルでも、言語と口調を選べます。オフにするまで、いつもの音声入力キーに反映されます。

結果は AI 整形で設定したサービスが作成し、整形をオフにしていても動きます。失敗したときはバーに原文を表示し、自動では入力しません。プライバシー指定アプリでは使えません。

話し終わったあとの通知は、初期設定では表示されません。貼り付けキーが送られたか確かめたいときは、「キーと翻訳」の「入力後に通知を表示」をオンにしてください。端末に文字が出ない場合は、通知のコピーアイコン、ウィジェットのパネル、または履歴から文章をコピーできます。Windows では[対応する端末やリモートデスクトップ](windows/README.md)用に **Ctrl+V**、**Ctrl+Shift+V**、**Shift+Insert** を選べます。Enter は自動送信されません。

## エンジンを選ぶ

日本語の音声入力には SenseVoice または Qwen3-ASR をお選びください。中国語と英語の入力中に下書きを確認するには X-ASR が使えます。ローカル認識にはモデルとサービスの設定が必要です。

| 目的 | おすすめ | 接続方法 |
| --- | --- | --- |
| CPU で素早く入力 | [SenseVoice](docs/LOCAL_ASR.md#sensevoice) | 専用ポートは `18413`。Qwen と併用できます。 |
| 中国語の入力、古いパソコン | [Paraformer](docs/LOCAL_ASR.md#paraformer) | メモリ使用量は SenseVoice の半分以下。日本語には対応せず、句読点も付かないため、AI 整形の併用を強くおすすめします。標準ポートは `18415`。 |
| 中国語と英語のストリーミング認識 | [X-ASR](docs/LOCAL_ASR.md#x-asr) | 入力欄でプレビューできます。標準ポートは `18414`。日本語の音声認識には対応していません。 |
| TaroBird の設定を活用 | [Qwen3-ASR](docs/LOCAL_ASR.md) | 最初に `8412` を確認します。清語専用の Qwen 常駐サービスは `18412` を使用します。 |
| API キーを利用 | [8 種類の接続先](docs/PROVIDERS.md) | Alibaba Qwen、Doubao、Gemini、Google STT、OpenAI、Groq、Deepgram、互換 API。利用料がかかる場合があります。 |

初期設定をスキップしても **認識と文章整形 → ローカル認識** から設定できます。`8412` で動作する互換 SenseVoice サービスも利用できます。画面は日本語、中国語、英語に対応し、認識できる言語はモデルによって異なります。

**中国語と英語のプレビュー。** X-ASR で「入力欄でリアルタイムプレビュー」をオンにすると、Mac ではカーソルのそばか録音バーに、Windows の直接入力では対応する入力欄に下書きが表示されます。録音中に <kbd>Esc</kbd> で取り消せます。

[X-ASR の設定方法](docs/LOCAL_ASR.md#x-asr) · プレビューが使えている場合はアプリの更新だけで利用できます。非対応の旧サービスでは[スクリプトを更新](scripts/xasr-worker.cjs)して再起動してください。モデルの再ダウンロードは不要です。

## 表記を覚えさせる

**AGY が HY になったのは、音声認識のとき？ それとも文章を整えたとき？**

**履歴 → 修正** で元の認識結果と入力された文章を比較できます。`HY` を `AGY` に直して保存します。検出した訂正には最初からチェックが入っているので、覚えさせたくない項目だけ外してください。`WHY` の中の文字はそのまま残ります。

一文字だけの修正には周囲の語も使えます。後から辞書に追加したり、修正文を残して学習だけを取り消したりできます。送信済みのメッセージは変わりません。入力欄でそのまま直すだけでも覚えます。

旧バージョンで名前が二つに分かれて登録された場合は、履歴からその修正を開き、フルネームにチェックを入れたまま「辞書に登録」を押します。フルネームが登録済みでも、元の修正と一致する二つの項目をまとめられます。「学習を取り消す」を押すと、修正した文章を残して辞書を元に戻せます。

**同じ読みの名前を使い分けるには** 「学習・予測と辞書」で「発音の近い語を直す」と「現在のウインドウを参照」が両方ともオンか確認します。たとえば中国語の人名「林辰宇」と「林晨雨」が辞書にある場合、直前の文に出てきた表記を優先できます。録音が終わった時点で得られた情報だけを使います。

## AI 整形

ローカルのルールだけでも文章を整えられます。素早く入力できる SenseVoice に **AI 整形** を組み合わせると、誤字や句読点を整えやすくなります。その分、少し待ち時間が増えます。初めて有効にすると、対象の発話を毎回整形します。設定済みの文字数や録音時間の条件は維持されます。

大幅な書き換えでも AI の整形結果を採用し、元の文も確認できます。翻訳を頼んでいないのに別の言語に変わった場合は、元の言語を優先します。

- **端末内で処理** · Ollama、LM Studio、llama.cpp、MLX。
- **自分のキーで利用** · DeepSeek、Qwen、Doubao、Gemini、OpenAI、Groq、互換サービス。
- **文章の仕上がり** · 整形の強さと文体を選び、独自の指示を追加できます。応答が遅いときはローカルの結果を先に使い、後から届いた修正案を採用するか選べます。

## そのほかの機能

**話した内容を失いません。** 前の音声を処理している間も次の録音を始められます。マイクの切断、スリープ、異常終了のあとも、録音を最長 7 日間再試行できます。保護対象アプリの録音は保存しません。

- **辞書** · 人名やプロジェクト名を登録し、語句やピンインで検索できます。JSON で読み込みと書き出しができます。
- **シーン** · チャット、コード、メール、メモごとに整え方が変わります。使用中のアプリに合わせて自動で選ぶこともできます。
- **句読点** · 標準、スペース区切り、句読点なしの 3 種類から選べます。
- **予測入力** · 候補を押すだけで、よく使う文を続けられます。自分のルールも追加できます。
- **フローティングボタンとメニューバー** · メイン画面を開かずに、音声入力の開始、モードの切り替え、最近の結果のコピーができます。
- **アプリ内アップデート** · GitHub Releases を確認し、ダウンロードを検証してからインストールします。

## データとプライバシー

- ローカル認識では音声は端末内に留まります。クラウド認識には接続先ごとの許可が必要です。認識リクエストに個人辞書は添付されません。
- オンラインの AI 整形を有効にすると、端末で修正した本文が送信されます。表記のヒントには、本文に登場する語を最大 10 件と、本文の語に発音が近い辞書の語を最大 8 件使用します。オフラインで使う場合はローカルモデルを選んでください。
- **現在のウインドウを参照**は初期設定でオンです。更新時には保存済みの設定を引き継ぎます。録音中にカーソル直前の文、ウインドウのタイトル、入力欄の上に見えている文字を端末内で辞書と照合します。ウインドウの内容は音声認識や AI 整形のリクエストに追加しません。文字を取得できない場合も通常どおり入力できます。
- **修正の学習**：どの語を直したかを知るため、入力後の約 1 分間（編集が続く間は最長 3 分）、その入力欄を読み取ります。比較は端末のメモリ内だけで行い、保存するのは「聞き間違えた語 → 正しい語」だけです。AI 整形がオンのときは、直した語だけを選んだ整形サービスに送り、覚えるべき語かどうかを判断します。パスワード欄とプライベートアプリは読み取りません。「学習・予測と辞書」でオフにできます。
- プライベートアプリでは端末内で認識と整形を行い、履歴を残さず、入力前に確認します。キーは OS の資格情報ストア、セッションのみ、環境変数のいずれかで管理できます。[詳細](SECURITY.md)

## ビルド

<a href="https://github.com/cloveric/tarovoice/actions/workflows/ci.yml"><img src="https://github.com/cloveric/tarovoice/actions/workflows/ci.yml/badge.svg?branch=main" height="22" alt="Mac CI" /></a> <a href="https://github.com/cloveric/tarovoice/actions/workflows/windows-ci.yml"><img src="https://github.com/cloveric/tarovoice/actions/workflows/windows-ci.yml/badge.svg?branch=main" height="22" alt="Windows CI" /></a>

Mac 版は SwiftUI と AppKit を使い、外部の Swift パッケージには依存しません。[Windows 版](windows/README.md)は Rust と egui で動作します。[ソース](https://github.com/cloveric/tarovoice)のルートで、該当するコマンドを実行してください。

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

[開発ガイド](docs/DEVELOPMENT.md) · [設計](docs/DESIGN.md) · [評価](eval/README.md) · [変更履歴](CHANGELOG.md) · [貢献方法](CONTRIBUTING.md)

## 謝辞

ローカルモデルや端末への入力、ショートカットを実際に試し、改善につながる声を届けてくださった [**LINUX DO コミュニティ**](https://linux.do/) の皆さんに感謝します。

TaroBird シリーズ · [Apache 2.0](LICENSE) · [第三者の権利表記](NOTICE) · [問題を報告](https://github.com/cloveric/tarovoice/issues)
