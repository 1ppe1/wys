# 変更履歴 / Changelog

この文書の形式は [Keep a Changelog](https://keepachangelog.com/ja/1.1.0/) に、版は [SemVer](https://semver.org/lang/ja/) の `0.y.z` に従う（ADR-0029）。`0.y` の間は、`y` を上げるときに言語の構文・組み込み・CLI が変わり得る。安定性の段階は [docs/stability.md](docs/stability.md)。

## [Unreleased]

### 修正

- **`openai` のプロバイダで、ツールを持つ agent がツールを呼ばなかった**（Ollama など。1ppe1/wys#49）。出力のスキーマを `response_format` で送ると、Ollama は出力をスキーマに縛り、ツールを呼べなくなる。ツールがある要求では、スキーマを system の指示として送る（ADR-0035 の改訂）。答えは今までどおりランタイムが検証する。OpenAI でも、ツールを持つ agent では strict の構造化出力を使わなくなる。
- `openai` のプロバイダで、応答が時間内に来なかったときのエラーが `request failed: Network Error` だった。`request failed: timed out` と書く。

## [0.2.0] - 2026-12-26

実際の agent プログラムを書いてテストできるようにする版。入力をファイルから読み、同じファイルにテストを書き、モデルなしで記録を作って再生できる。OpenAI 互換の API（手元の Ollama など）でも動く。

### 変更（破壊的）

- **`wys llm-proxy` は引数を受け付けなくなった**（ADR-0035 論点 1）。余分な引数があれば失敗する。
- **`wys test` は `WYS_LLM_` で始まる環境変数（プロバイダ・モデル・proxy・記録）を、テストのプロセスに渡さない**（ADR-0033）。テストは常に既定のモックで動き、プロバイダを export したシェルでもネットワークに出ない。`WYS_CAPABILITIES` / `WYS_APPROVAL` / `WYS_AUDIT` / `WYS_TRACE` は渡す。環境のプロバイダでテストを回していた場合は、`wys run` で動かす。
- **組み込みの名前 `read_file` / `env` と型の名前 `IoError` が予約された**（ADR-0034）。同じ名前の利用者の関数と型は E0209 になる。`env` という名前のローカル変数は使える。
- **`WYS_CAPABILITIES` を設定している場合、`fs` / `env` は名前を書かない限り外れる**（未知の名前は無視 = 縮小、の規則のまま）。

### 追加

- **`WYS_LLM_PROVIDER=openai`**: OpenAI 互換の Chat Completions API（OpenAI、手元の Ollama・vLLM など）のプロバイダ（ADR-0035）。新しい副コマンド `wys llm-proxy-openai` が `OPENAI_API_KEY` を読み、接続先は `WYS_LLM_OPENAI_BASE_URL`（`http://` はループバックだけ）。モデル名（`WYS_LLM_MODEL`）は必須。費用は計算しないので、`max_cost_usd` のある agent は止まる。`env("OPENAI_API_KEY")` は `None`。`wys eval --record` は `WYS_LLM_OPENAI_BASE_URL` を残す。
- **`read_file(path) -> Result[str, IoError]` と `env(name) -> str | None`**（ADR-0034）。新しい Effect / Capability `fs` と `env` を実行時に強制する（agent の既定は `io, llm` のまま）。`read_file` の拒否は `Err(kind="denied")`、`env` の拒否は実行時エラー。ファイルは 16 MiB まで、不正な UTF-8 は `Err`、通常のファイル以外は `Err(kind="other")`（書き手のいない FIFO でも止まらない）。`env("ANTHROPIC_API_KEY")` は `None`（事故を減らすためで、保証ではない）。`fs` / `env` はサンドボックスではない（`docs/security.md` 3 章）。
- **`WYS_LLM_PROVIDER=mock:<path>`**: 応答の JSON 行のファイルを 1 行ずつ返すモック（ADR-0033）。子プロセスもネットワークも使わない。`WYS_LLM_RECORD` と組み合わせて、実際のモデルなしに記録を作れる。応答はほかのプロバイダと同じ検査を通り、`llm_mock_push` は実行時エラー、記録のヘッダの `provider` は `mock`。
- AI SDK のガイドに「テストと本番を 1 つのファイルに書く」（テストの応答は `test_*` の中で `llm_mock_push` し、`main` には書かない）。
- **agent の例**（`examples/agents/`）を新しい書き方に: 入力をファイルから読み（`-- <ファイル>`）、同じファイルに `test_*` を書く。記録は `replies.jsonl` を `mock:` で返して作り直した。承認つきのツールの例（`refund`）を追加。

### 変更

- CI で VS Code の拡張を実際の VS Code の中で起動し、`wys lsp` の診断とホバーが届くことを確かめる（`editors/vscode` の `npm run test:launch`。1ppe1/wys#31）。

### 修正

- ランタイムの `dict` の追加と削除（`wys_dict_push` / `wys_dict_erase`）で、可変参照と生ポインタの読み出しが重なっていた（Stacked Borrows の違反）。Miri で見つけて直した（1ppe1/wys#32）。挙動は変わらない。

## [0.1.1] - 2026-11-17

言語・コンパイラ・ランタイムの挙動は変えていない。試す障壁を下げるための版。

### 追加

- **英語の文書**: `README.md` を英語にし、日本語は `README.ja.md` へ。入門・AI SDK・セキュリティ・安定性の英訳（`docs/en/`）。日本語が正（ADR-0031、Proposed）。英訳と README のコード例もテストで実行する。
- **VS Code の拡張**（`editors/vscode/`、Release に `.vsix` を添付）: `.wys` と Markdown の `wys` のコードブロックの色付け、`wys lsp` による診断・ホバー・定義ジャンプ・quickfix・整形。
- **Homebrew**: `brew install 1ppe1/wys/wys`（tap `1ppe1/homebrew-wys`。ADR-0032、Proposed）。
- **1 行でのインストール**: `curl -fsSL https://raw.githubusercontent.com/1ppe1/wys/main/scripts/install.sh | sh`（`install.sh` 自体は 0.1.0 と同じ）。
- **agent の例**（`examples/agents/`）: 型付きの抽出（`extract`）と、予算でランタイムが止める例（`budget`）。実際のモデル（`WYS_LLM_PROVIDER=anthropic`）でも、同梱の記録の再生でも動く。
- **README**: 承認のないツールの呼び出しをランタイムが止める、`agent_demo` の実際の出力。

### 変更

- `scripts/release.sh --vsix` で拡張も作り、`SHA256SUMS` に含める。拡張の版がコンパイラの版と違えば止める。
- CI は全履歴をチェックアウトし、英訳が元の文書より古くなっていないかを警告する（`scripts/check-translations.sh`）。

## [0.1.0] - 2026-11-12

最初の公開版。Phase 1（言語・Native の MVP）と Phase 2（AI ネイティブ MVP）の範囲。

### 追加

- **言語**: Python に近いインデントの構文。`int` / `float` / `bool` / `str` / `None`、Union（`T | None`）と絞り込み、レコード（構造的・不変）、Generics（単相化）、`match` と網羅性の検査、`Result[T, E]` と `?`、`list` / `dict`、`for`、モジュール（`import`、`pub`）、`async` / `await` と `spawn`、Effect の注釈（`uses`）と推論。
- **コンパイラ**: LLVM IR を生成して clang でリンクし、ランタイムを静的リンクした単独の実行ファイルを作る。ARC（参照カウント）と Move 最適化。Debug / Release（`--release` で -O2）、AddressSanitizer のビルド。
- **外部の値**: `Unknown`、`parse_json` / `to_json`、`validate[T]`（型に合うかを検査し、どこが違うかを返す）。
- **Python 連携**: CPython 3.14 の埋め込み、例外を `Result` に変換する。
- **AI SDK**: 型付きの `llm_generate[T]`、`@tool` / `@agent`、Capability・承認・予算（トークン・費用・時間）のランタイム強制、監査ログ（`WYS_AUDIT`）、トレース（`WYS_TRACE`）、記録と再生（`WYS_LLM_RECORD` / `replay:`）、評価ケース（`wys eval`）、Anthropic のプロバイダと `wys llm-proxy`（API キーを proxy だけが持つ）。
- **道具**: `wys check`（機械向けの JSON 診断）、`build`、`run`、`test`、`fmt`、`explain`（エラーコードと、型・絞り込み・ARC の理由）、`lsp`（診断・ホバー・定義ジャンプ・quickfix・整形）、`--version` / `version --format json`。
- **配布**: `scripts/release.sh`（`bin/` + `lib/` のアーカイブと `SHA256SUMS`）、`scripts/install.sh`（SHA-256 を確かめてから入れる）。対象は macOS arm64（Tier 1）と Linux x86_64（Tier 2）。
- **文書**: 入門、AI SDK、Python 連携、リファレンス、セキュリティ、ベンチマーク、安定性。

[0.2.0]: https://github.com/1ppe1/wys/releases/tag/v0.2.0
[0.1.1]: https://github.com/1ppe1/wys/releases/tag/v0.1.1
[0.1.0]: https://github.com/1ppe1/wys/releases/tag/v0.1.0
