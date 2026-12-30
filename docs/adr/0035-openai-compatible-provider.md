# ADR-0035: OpenAI 互換のプロバイダ（`WYS_LLM_PROVIDER=openai`）

- **状態:** Accepted（2026-12-25、ユーザーが承認。論点 0 は案A = 0.2.0 に入れる）
- **日付:** 2026-12-25（2026-12-30 に論点 5 を改訂。末尾の「改訂」）
- **関連:** AI-002、AI-006、NFR-005、未決定事項 10、ADR-0023（論点 1〜6 のプロバイダ・proxy・秘密情報）、ADR-0025（論点 12・13 の価格表と費用の上限）、ADR-0033（論点 2 の `wys test` と `WYS_LLM_*`）、ADR-0034（論点 7 の保護する名前）、ADR-0023 論点 3（proxy の既定のモデル。`openai` には既定がない）、`docs/design/ai-sdk.md` 8 章、`docs/plans/0.2.0.md` T5、1ppe1/wys#30

## 背景

実プロバイダは Anthropic（`WYS_LLM_PROVIDER=anthropic` = `wys llm-proxy`）だけで、ほかのモデルは利用者が `cmd:<path>` のプロバイダを自分で書くしかない（ADR-0023 論点 1）。

- OpenAI の Chat Completions API の形（`POST {base}/chat/completions`）は、OpenAI のほか、手元でモデルを動かすサーバー（Ollama、vLLM、llama.cpp の server など）も受け付ける。
- 手元のモデルにつなげば、費用もキーもなしに実際のモデルで試せる。0.1.x を試す障壁の 1 つは「Anthropic のキーと費用が要る」こと。
- ただし、Anthropic 以外で動かしたいという声はまだない（`docs/plans/0.2.0.md` の Context）。**入れるかどうか自体をこの ADR の論点 0 とし、T5 を週 3 の終わりにユーザーが判断する。**
- ランタイムに HTTP クライアントは入れない（ADR-0023 論点 1。TLS で staticlib が膨らみ、秘密情報がランタイムに入る）。adapter は proxy に置く。

決めること:

0. 入れるか（0.2.0 に入れる / 後の版に送る / 入れずに `cmd:` の例だけ置く）。
1. 選び方と proxy の起動のしかた。
2. 接続先の設定と、`http://` を許す範囲。
3. キーの扱い。
4. モデルの決め方。
5. 要求の変換（会話・ツール・出力のスキーマ・`max_tokens`）。
6. 応答の変換（本文・ツールの要求・停止の理由・拒否・使用量）。
7. 費用。
8. 記録・再生・`wys test`。
9. 範囲外。
10. テスト。

## 選択肢

### 論点 0（入れるか）

- **案A: 0.2.0 に入れる（この ADR の論点 1〜10）。**
  - 利点: 手元のモデルで費用なしに試せる。OpenAI の利用者も試せる。変更は proxy と、ランタイムのプロバイダの選択の数行に閉じる（言語・型・ABI は変えない）。
  - 欠点: 根拠は推測。adapter を 2 つ保守する（API の変更を追う、形の違うサーバーの差を吸収する）。
- **案B: 後の版に送る。** 投稿後に「Anthropic 以外で動かしたい」が複数来たら入れる（計画の「順序を変えるもの」の表と同じ条件）。
  - 利点: 推測で保守の対象を増やさない。
  - 欠点: 試す障壁が残る。
- **案C: 入れずに、`cmd:` の adapter の例（数十行のスクリプト）を `examples/` に置く。**
  - 利点: ランタイムも proxy も変えない。
  - 欠点: スクリプトの言語（Python など）が要る。キーの扱いと `http://` の制限を利用者に任せることになる。例の保守もいる。

### 論点 1（選び方）

- **案A: `WYS_LLM_PROVIDER=openai` で、ランタイムが `wys llm-proxy --api openai` を起動する。** 既定の `--api anthropic` は今と同じ。副コマンドが増えない。ただし 0.1.x の `wys llm-proxy` は引数を見ないので、古い `wys` を起動すると本文が Anthropic に行く（開く方向）。
- **案B: 別の副コマンド（`wys llm-proxy-openai`）。** 副コマンドが 1 つ増える。探索（`WYS_LLM_PROXY` が指す `wys`）は共有でき、古い `wys` では未知のコマンドとして起動に失敗する（閉じる方向）。
- **案C: `WYS_LLM_PROVIDER=openai:<base URL>` のように値に接続先を含める。** 記録のヘッダやトレースに URL が残りやすく、`cmd:` の形とも紛れる。

### 論点 2（接続先）

- **案A: `WYS_LLM_OPENAI_BASE_URL`（既定 `https://api.openai.com/v1`）。`https://` はどこでも、`http://` はループバック（`localhost`、`127.0.0.0/8`、`::1`）だけ。** 要求は `{base}/chat/completions`。
- **案B: `http://` も制限しない。** 社内のサーバーにも平文でつなげるが、キーが平文で流れる。
- **案C: 接続先を固定（OpenAI だけ）。** 手元のモデルにつなげず、この ADR の主な利点がなくなる。

### 論点 7（費用）

- **案A: 価格表を入れない。** `cost_usd` を付けないので、`max_cost_usd` のある agent は「費用が分からない」として止まる（ADR-0025 論点 13 の閉じる方向）。
- **案B: OpenAI のモデルの価格表を proxy に置く。** 互換サーバーではモデル名が自由なので照合を誤り得る（手元のモデルに OpenAI の価格を付ける、またはその逆）。表の保守も 2 倍になる。
- **案C: 利用者が単価を環境変数で与える（`WYS_LLM_PRICE=入力,出力`）。** 費用の上限が使えるが、誤った単価で上限が守られない状態を作り得る。

## 確かめたこと（2026-12-25、公式の文書）

- OpenAI の Chat Completions（https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create）: `max_tokens` は非推奨で `max_completion_tokens`。`response_format` の `json_schema` は `name`（英数字・`_`・`-`、64 文字まで）・`schema`・`strict`（既定 false）。`parallel_tool_calls` の既定は true。`tool_calls[].function.arguments` は JSON の文字列で、正しい JSON とは限らない。ツールの結果のメッセージに `is_error` に当たる項目はない。`finish_reason` は `stop` / `length` / `tool_calls` / `content_filter`（/ 非推奨の `function_call`）。`message.refusal` は文字列か null。使用量は `usage.prompt_tokens` / `completion_tokens`。推論のモデルでは `developer` が `system` に代わる。
- strict の制約（https://developers.openai.com/api/docs/guides/structured-outputs）: 最上位は object（最上位の `anyOf` は不可）、すべてのオブジェクトに `additionalProperties: false`、全項目が `required`（省略できる項目は null を許す型で表す）。
- Ollama（https://docs.ollama.com/api/openai-compatibility）: 既定の接続先は `http://localhost:11434/v1/`、キーは無視する。`response_format` を受け付けるが、`json_schema.schema` だけを読む。`tool_choice` は未対応、`parallel_tool_calls` は受け取らない（黙って無視すると推測）。`max_tokens` と `max_completion_tokens` の両方を受け付ける。ツールの要求の `id` と、文字列の `arguments` を返す。`refusal` はない。
- vLLM: `max_tokens` と `max_completion_tokens` の両方を受け付ける。キーは `--api-key` を設定したときだけ検査する。エラーの `code` は数値。
- OpenAI は新しい作業には Responses API を勧めているが、Chat Completions は引き続きサポートしている（https://developers.openai.com/api/docs/guides/migrate-to-responses）。
- 確かめていないこと: Chat Completions で推論のモデルとツールを組み合わせたときの制限、llama.cpp の server の対応。実装の前に確かめる。

## 決定

**論点 0 は案A（0.2.0 に入れる）。2026-12-25 にユーザーが決めた。** 以下はその決定。

| 論点 | 決定 | 採らない案 | 理由 |
|---|---|---|---|
| 1. 選び方 | `WYS_LLM_PROVIDER=openai` で、ランタイムが**別の副コマンド `wys llm-proxy-openai`** を起動する（探索は ADR-0023 論点 4 と同じ。`WYS_LLM_PROXY` → 埋めたコンパイラ → `PATH`）。`wys llm-proxy` は今と同じ Anthropic で、今後は余分な引数を拒否する。プロトコルは v1 のまま（要求・応答の形は変えない）。未知の値のエラーの文面に `openai` を足す | 案A（`wys llm-proxy --api openai`）、案C（値に URL） | 0.1.x の `wys llm-proxy` は引数を見ないので、`PATH` や `WYS_LLM_PROXY` の先が古い版だと `--api openai` を無視して本文を Anthropic に送ってしまう。別の副コマンドなら、古い版では未知のコマンドとして起動に失敗する（閉じる方向）。URL は記録やトレースに残さない |
| 2. 接続先 | `WYS_LLM_OPENAI_BASE_URL`（既定 `https://api.openai.com/v1`、末尾の `/` は除く）。URL のパーサで読み、次のどれかなら最初の要求で `error` 行（`Err(kind="provider")`）を返して送らない: URL として読めない、スキームが `https` / `http` でない、userinfo・クエリ・フラグメントがある、`http` なのにホストがループバックでない。**ループバックの判定はパーサが返すホストで行う**: ドメイン名は `localhost` との完全一致だけ、IPv4 / IPv6 のアドレスは `is_loopback()`（`127.0.0.0/8`、`::1`）。名前の解決はしない（`localhost.example.com`、`127.0.0.1.nip.io`、`[::ffff:127.0.0.1]` は拒否）。環境の HTTP プロキシの設定は読まない（ureq の `try_proxy_from_env` は既定の false のまま）。リダイレクトは追わず、3xx は `error` 行 `HTTP 3xx (redirects are not followed)`（`Location` は書かない）。検証の失敗の文面に URL を出さない | 案B（`http` を制限しない）、案C（固定） | キーを平文で外に流さない。ureq は URL の userinfo を Basic 認証に使うので拒否する。手元のサーバー（Ollama の既定 `http://localhost:11434/v1` など）はそのまま使える。リダイレクトで別のホストにキーを送らない |
| 3. キー | `OPENAI_API_KEY` を読むのは proxy だけ（ADR-0023 論点 6 と同じ）。あれば `Authorization: Bearer <key>` を送る（ループバックの `http` でも送る。`docs/security.md` に書く）。**接続先がループバックでないのにキーがなければ**、最初の要求で `error` 行（`OPENAI_API_KEY is not set`）。ループバックならキーなしで送る（手元のサーバーの多くはキーを要らない）。`env("OPENAI_API_KEY")` も `None` にする（ADR-0034 論点 7 の保護する名前に足す。事故を減らすためで、保証ではない）。**エラーの文面:** HTTP の状態と、本文の `error.type`・`error.message`・`error.code`（文字列か数値）だけ。キーの値が含まれていれば伏せ字にし、全体を 1 KiB に切り詰める（悪意のあるサーバーや、キーの一部を返す API への備え）。転送の失敗（接続できない、タイムアウトなど）は種類だけを書き、URL を含めない（既存の `request failed: {e}` は ureq の表示が URL で始まるので使わない） | キーをランタイムが読んで渡す | 既存の Anthropic の経路と同じ境界にする。`error` 行の文面は記録の `reply` とトレースに残る |
| 4. モデル | 要求の `model` → `WYS_LLM_MODEL` の順。**既定のモデルは持たない**（どちらもなければ `error` 行 `set WYS_LLM_MODEL to the model name`） | OpenAI のモデルを既定にする | 互換サーバーではモデル名が自由で、既定が当たらない。黙って有料のモデルを選ばない |
| 5. 要求の変換 | `system` → 先頭の `{"role":"system"}`。`user` → `{"role":"user"}`。前の応答の `assistant` → proxy が前の応答の `assistant` に入れた値をそのまま戻す。proxy は応答の `message` から `role`・`content`・`tool_calls` の 3 項目だけを取り出して `assistant` に入れる（ランタイムは `assistant` を中身を見ずに戻す。ADR-0023 論点 2）。`assistant` が文字列なら（会話の履歴を利用者が書いた場合）`{"role":"assistant","content":str}` にする。ツールの結果 → `{"role":"tool","tool_call_id":id,"content":content}`（`is_error` に当たる項目はないので、真なら本文の先頭に `error: ` を付ける）。ツール → `{"type":"function","function":{"name","description","parameters":input_schema}}`、ツールがあれば `parallel_tool_calls: false`（Ollama は無視するが、ランタイムは複数のツールの要求を 1 つずつ検査して実行するので、安全側の性質は変わらない）。`system` は `developer` にしない（互換サーバーの多くは `developer` を解さない）。出力のスキーマ →（ツールがない要求だけ。ある要求は末尾の「改訂」）`response_format: {"type":"json_schema","json_schema":{"name":"output","schema":…,"strict":S}}`。`S` は、スキーマが strict の制約を満たすときだけ `true`、ほかは `false`（ベストエフォート）。コンパイラのスキーマ（`crates/wys_backend/src/schema.rs`）では、record は満たし（`additionalProperties: false`、全項目 `required`）、`T | None` の項目も満たす（`anyOf` に `{"type":"null"}`）。満たさないのは `dict[str, V]`（`additionalProperties` がスキーマ）、`Unknown`（`{}`）、最上位の union / list / スカラー。proxy は「最上位が record で、再帰的に `dict` と `{}` を含まない」ときだけ `true` にする。どちらでも出力はランタイムが検証する（Ollama は `schema` だけを読み `strict` を無視する）。`strict: false` ではモデルが従う保証がなく、`Err(kind="schema")` が増え得ることを文書に書く。上限は要求の `max_tokens` を `max_completion_tokens` として送る（0 なら送らない。OpenAI では `max_tokens` は非推奨、Ollama と vLLM は両方を受け付ける）。タイムアウトは Anthropic の経路と同じ（要求の `timeout_ms` と 600 秒の小さいほう） | Responses API に送る | Chat Completions の形が互換サーバーの共通部分。出力の検証はランタイムにあるので、サーバーの構造化出力の対応の差は安全側に倒れる |
| 6. 応答の変換 | `choices[0].message` を読む。**`choices[0].message` がない、または `usage.prompt_tokens` / `completion_tokens` が 0 以上の整数でなければ、proxy が `error` 行（`malformed API response`）を返す**（ランタイムは欠けた `usage` を 0 の正常として扱い、`content` の null は空の本文になるので、proxy で閉じる）。本文 = `content`（`null` は空）。ツールの要求 = `tool_calls[].function`（`arguments` は JSON の文字列なので読む。空の文字列は `{}`。読めなければ `error` 行 `malformed tool arguments`）。`id` がなければ `call_<この応答までの assistant の発話の数>_<n>` を振り、**`assistant` に入れる `message.tool_calls[].id` にも同じ値を書く**（次の要求の `tool_call_id` と食い違わない。ターンをまたいで重複しない）。停止の理由 = `finish_reason` を `stop` → `end_turn`、`tool_calls` → `tool_use`、`length` → `max_tokens` に写し、ほかはそのまま。`refusal` が空でない、または `finish_reason` が `content_filter` なら `error` 行。使用量 = `prompt_tokens` → `input_tokens`、`completion_tokens` → `output_tokens`（キャッシュの内訳は写さない）。**200 の応答から作る `error` 行には、すべて `usage` を添える**（`usage` のない `error` 行は課金なしとみなされる。ADR-0025 論点 13） | 互換サーバーごとの差を個別に吸収する | 共通部分だけを写し、外れたものは `Err(kind="provider")` にする。予算と費用の判定をすり抜けさせない |
| 7. 費用 | 案A（価格表を入れない。`cost_usd` を付けない）。`max_cost_usd` のある agent はこのプロバイダでは止まることを文書に書く | 案B（価格表）、案C（単価の環境変数） | 照合を誤った価格で上限が守られない状態を作らない。需要が出たら案C を見直す |
| 8. 記録・再生・テスト | 記録のヘッダの `provider` は `openai`、`model` は今と同じく `WYS_LLM_MODEL`。要求の形は変えないので、指紋・再生はそのまま。`WYS_LLM_OPENAI_BASE_URL` は `WYS_LLM_` で始まるので、`wys test` は子プロセスに渡さない（ADR-0033 論点 2）。`wys eval` も外す（`eval.rs` の `is_ai_env`）。ただし **`wys eval --record` は `is_provider_env` に `WYS_LLM_OPENAI_BASE_URL` を足して残す**（外すと、手元のサーバーのつもりの記録が既定の OpenAI にキー付きで送られる）。URL は記録・トレース・監査に書かない | URL を記録のヘッダに残す | 記録を共有しても接続先（社内のホスト名など）が漏れない |
| 9. 範囲外 | Responses API、ストリーミング、埋め込み、画像、Azure 固有の認証（`api-key` ヘッダ）、サーバーごとの拡張の項目。必要なら `cmd:` で書ける | — | 規模を proxy の変換 1 つに保つ |
| 10. テスト | proxy の単体テスト（要求と応答の変換、URL の検証とループバックの判定（`localhost.example.com`、`127.0.0.1.nip.io`、`http://localhost@evil.example`、`[::ffff:127.0.0.1]` の拒否を含む）、キーの要否、エラーの文面の伏せ字と URL を含まないこと、3xx、`finish_reason` と拒否の写し方、壊れた `arguments` と欠けた `usage`、振った `id` が `assistant` にも入ること、strict の判定）。e2e: テストの中で `127.0.0.1` に小さな HTTP サーバーを立て、`WYS_LLM_PROVIDER=openai` で `tool_calls` → ツールの結果 → 構造化出力の往復と、ループバックでない `http` の拒否を確かめる（CI はネットワークに出ない）。実際の往復はユーザーの環境で 1 回（Ollama か OpenAI。`scripts/llm-smoke.sh` で `openai` も選べるようにする） | CI で実際の API を呼ぶ | 費用とキーを CI に置かない |

## 影響

- **変えるもの:** `crates/wys_cli/src/llm_proxy.rs`（OpenAI の変換と副コマンド `llm-proxy-openai`。Anthropic の経路は変えず、余分な引数の拒否だけ足す）、`crates/wys_cli/src/main.rs`（副コマンド）、`crates/wys_cli/src/eval.rs`（`is_provider_env`）、`crates/wys_runtime/src/ai.rs`（`openai` の選択・起動・`provider_kind`・未知の値の文面）、`crates/wys_runtime/src/io.rs`（保護する名前に `OPENAI_API_KEY`）、`scripts/llm-smoke.sh`。言語・型・ABI・プロトコルの `v` は変えない。
- **破壊的変更:** なし（`openai` は今は未知の値で `Err(kind="provider")`）。`env("OPENAI_API_KEY")` が `None` になるのは、0.2.0 で入れたばかりの `env` の範囲の変更。
- **更新する文書:** `docs/design/ai-sdk.md`（8.1 の選択、8.3 の proxy、11 章の環境変数）、`docs/guide/ai-sdk.md` と英訳（手元のモデルで動かす手順、`max_cost_usd` が止まること）、`docs/security.md` と英訳（キー、`http` はループバックだけ、保護する名前）、`docs/guide/reference.md`、用語集、CHANGELOG、CLAUDE.md のコマンド例、ADR 一覧と未決定事項 10 の欄。
- **見直す条件:** 互換サーバーの差で `malformed provider response` の報告が複数来たら、論点 6 の吸収の範囲を広げる。費用の上限を使いたい声が出たら論点 7 の案C。OpenAI が Chat Completions を廃止に向けたら、Responses API の adapter を別の ADR で決める。

## 改訂（2026-12-30、1ppe1/wys#49）

論点 5 の「出力のスキーマ」を変えた。ユーザーが案A を選んだ。

- **見つけたこと:** 手元の Ollama（0.31.1、qwen2.5:3b / 7b）で、ツールを持つ agent が `llm_generate[T]` を呼ぶと、ツールがまったく呼ばれなかった。Ollama は `response_format` があると出力をスキーマに縛り、ツールの呼び出しを出せない。同じ要求から `response_format` を外すと、毎回ツールを呼んだ。OpenAI の API はツールと `response_format` を同時に扱える（最後の答えだけをスキーマに合わせる）。
- **決定（案A）:** ツールがある要求では `response_format` を送らない。代わりに system の末尾（system がなければ新しい system）に、「ツールを呼ばずに最後の答えを返すときは、このスキーマに合う JSON だけを、コードの囲みもほかの文もなしで返す」という指示とスキーマを書く。ツールがない要求は今までどおり `response_format`。
- **退けた案:** 環境変数で選ぶ（案B。既定のままでは Ollama で壊れたまま）。接続先がループバックのときだけ（案C。手元以外の vLLM などが直らない）。
- **影響:** OpenAI 本家でも、ツールを持つ agent では strict の構造化出力を使わなくなる。答えは今までどおりランタイムが `T` として検証するので、安全側の性質は変わらない（型に合わなければ `Err(kind="schema")`）。指示に従わないモデルでは `Err(kind="schema")` が増え得る。プロトコルの `v`・言語・ABI は変えない。
- **あわせて直したこと:** 応答が `timeout_ms` までに来ないとき、エラーが `request failed: Network Error` と出ていた。`request failed: timed out` と書く。
