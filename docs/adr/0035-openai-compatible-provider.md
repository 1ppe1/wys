# ADR-0035: OpenAI 互換のプロバイダ（`WYS_LLM_PROVIDER=openai`）

- **状態:** Proposed
- **日付:** 2026-12-25
- **関連:** AI-002、AI-006、NFR-005、未決定事項 10、ADR-0023（論点 1〜6 のプロバイダ・proxy・秘密情報）、ADR-0025（論点 12・13 の価格表と費用の上限）、ADR-0033（論点 2 の `wys test` と `WYS_LLM_*`）、ADR-0034（論点 7 の保護する名前）、`docs/design/ai-sdk.md` 8 章、`docs/plans/0.2.0.md` T5、1ppe1/wys#30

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

- **案A: `WYS_LLM_PROVIDER=openai` で、ランタイムが `wys llm-proxy --api openai` を起動する。** 既定の `--api anthropic` は今と同じ。
- **案B: 別の副コマンド（`wys llm-proxy-openai`）。** 副コマンドが増え、探索（`WYS_LLM_PROXY`）の規則も 2 つになる。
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

**論点 0 はユーザーが決める（推奨: 案A。ただし投稿の反応を見てから）。** 以下は案A を採る場合の決定。

| 論点 | 決定 | 採らない案 | 理由 |
|---|---|---|---|
| 1. 選び方 | `WYS_LLM_PROVIDER=openai` で、ランタイムが `wys llm-proxy --api openai` を起動する（探索は ADR-0023 論点 4 と同じ。`WYS_LLM_PROXY` → 埋めたコンパイラ → `PATH`）。`wys llm-proxy` の引数なしは今と同じ Anthropic。未知の `--api` の値は起動時のエラー。プロトコルは v1 のまま（要求・応答の形は変えない）。未知の値のエラーの文面に `openai` を足す | 案B（副コマンドを増やす）、案C（値に URL） | 起動・探索・終了の経路を共有できる。URL は記録やトレースに残さない |
| 2. 接続先 | `WYS_LLM_OPENAI_BASE_URL`（既定 `https://api.openai.com/v1`、末尾の `/` は除く）。スキームが `https` ならどこでも、`http` はホストがループバック（`localhost`、`127.0.0.0/8`、`::1`）のときだけ。それ以外（ほかのスキーム、ループバックでない `http`、URL として読めない）は、最初の要求で `error` 行（`Err(kind="provider")`）を返し、送らない。名前の解決はしない（`localhost` 以外のホスト名はループバックとみなさない）。リダイレクトは追わない | 案B（`http` を制限しない）、案C（固定） | キーを平文で外に流さない。手元のサーバー（Ollama の既定 `http://localhost:11434/v1` など）はそのまま使える。リダイレクトで別のホストにキーを送らない |
| 3. キー | `OPENAI_API_KEY` を読むのは proxy だけ（ADR-0023 論点 6 と同じ）。あれば `Authorization: Bearer <key>` を送る。**接続先がループバックでないのにキーがなければ**、最初の要求で `error` 行（`OPENAI_API_KEY is not set`）。ループバックならキーなしで送る（手元のサーバーの多くはキーを要らない）。`env("OPENAI_API_KEY")` も `None` にする（ADR-0034 論点 7 の保護する名前に足す。事故を減らすためで、保証ではない）。エラーの文面は HTTP の状態と、本文の `error.type`・`error.message`（あれば `error.code`。文字列か数値）だけ | キーをランタイムが読んで渡す | 既存の Anthropic の経路と同じ境界にする |
| 4. モデル | 要求の `model` → `WYS_LLM_MODEL` の順。**既定のモデルは持たない**（どちらもなければ `error` 行 `set WYS_LLM_MODEL to the model name`） | OpenAI のモデルを既定にする | 互換サーバーではモデル名が自由で、既定が当たらない。黙って有料のモデルを選ばない |
| 5. 要求の変換 | `system` → 先頭の `{"role":"system"}`。`user` → `{"role":"user"}`。前の応答の `assistant` → proxy が前の応答の `assistant` に入れた Chat Completions の `message`（`role`・`content`・`tool_calls`）をそのまま戻す（ランタイムは `assistant` を中身を見ずに戻す。ADR-0023 論点 2）。ツールの結果 → `{"role":"tool","tool_call_id":id,"content":content}`（`is_error` に当たる項目はないので、真なら本文の先頭に `error: ` を付ける）。ツール → `{"type":"function","function":{"name","description","parameters":input_schema}}`、ツールがあれば `parallel_tool_calls: false`（Ollama は無視するが、ランタイムは複数のツールの要求を 1 つずつ検査して実行するので、安全側の性質は変わらない）。`system` は `developer` にしない（互換サーバーの多くは `developer` を解さない）。出力のスキーマ → 最上位が `object` のときだけ `response_format: {"type":"json_schema","json_schema":{"name":"output","schema":…,"strict":true}}`（strict は最上位が object で、すべてのオブジェクトが `additionalProperties: false`、全項目が `required` であることを求める。ランタイムのスキーマがこれを満たすかを実装の時点で確かめ、満たさない形では `response_format` を送らない）。最上位が object でなければ送らない。どちらの場合も、出力はランタイムが検証する（Ollama は `schema` だけを読み `strict` を無視する）。上限は要求の `max_tokens` を `max_completion_tokens` として送る（0 なら送らない。OpenAI では `max_tokens` は非推奨、Ollama と vLLM は両方を受け付ける） | Responses API に送る | Chat Completions の形が互換サーバーの共通部分。出力の検証はランタイムにあるので、サーバーの構造化出力の対応の差は安全側に倒れる |
| 6. 応答の変換 | `choices[0].message` を読む。本文 = `content`（`null` は空）。ツールの要求 = `tool_calls[].function`（`arguments` は JSON の文字列なので読む。読めなければ `error` 行 `malformed tool arguments`。`id` がなければ `call_<n>` を振る）。停止の理由 = `finish_reason` を `stop` → `end_turn`、`tool_calls` → `tool_use`、`length` → `max_tokens` に写し、ほかはそのまま。`refusal` が空でない、または `finish_reason` が `content_filter` なら `error` 行（使用量があれば添える。Anthropic の `refusal` と同じ扱い）。使用量 = `usage.prompt_tokens` → `input_tokens`、`completion_tokens` → `output_tokens`（キャッシュの内訳は写さない）。`choices` が空・`usage` がないなどは、ランタイムの既存の検査（`malformed provider response`）に任せる | 互換サーバーごとの差を個別に吸収する | 共通部分だけを写し、外れたものはランタイムの検査で `Err(kind="provider")` にする |
| 7. 費用 | 案A（価格表を入れない。`cost_usd` を付けない）。`max_cost_usd` のある agent はこのプロバイダでは止まることを文書に書く | 案B（価格表）、案C（単価の環境変数） | 照合を誤った価格で上限が守られない状態を作らない。需要が出たら案C を見直す |
| 8. 記録・再生・テスト | 記録のヘッダの `provider` は `openai`、`model` は今と同じく `WYS_LLM_MODEL`。要求の形は変えないので、指紋・再生はそのまま。`WYS_LLM_OPENAI_BASE_URL` は `WYS_LLM_` で始まるので、`wys test` は子プロセスに渡さない（ADR-0033 論点 2）。`wys eval` も外す（`eval.rs` の `is_ai_env` は `WYS_LLM_` で始まる名前を外す。確かめ済み）。URL は記録・トレース・監査に書かない | URL を記録のヘッダに残す | 記録を共有しても接続先（社内のホスト名など）が漏れない |
| 9. 範囲外 | Responses API、ストリーミング、埋め込み、画像、Azure 固有の認証（`api-key` ヘッダ）、サーバーごとの拡張の項目。必要なら `cmd:` で書ける | — | 規模を proxy の変換 1 つに保つ |
| 10. テスト | proxy の単体テスト（要求と応答の変換、`http` の判定、キーの要否、`finish_reason` と拒否の写し方、壊れた `arguments`）。e2e: テストの中で `127.0.0.1` に小さな HTTP サーバーを立て、`WYS_LLM_PROVIDER=openai` で `tool_calls` → ツールの結果 → 構造化出力の往復と、ループバックでない `http` の拒否を確かめる（CI はネットワークに出ない）。実際の往復はユーザーの環境で 1 回（Ollama か OpenAI。`scripts/llm-smoke.sh` に `--api openai` を足す） | CI で実際の API を呼ぶ | 費用とキーを CI に置かない |

## 影響

- **変えるもの:** `crates/wys_cli/src/llm_proxy.rs`（`--api openai` の変換。Anthropic の経路は変えない）、`crates/wys_runtime/src/ai.rs`（`openai` の選択・起動の引数・`provider_kind`・未知の値の文面）、`crates/wys_runtime/src/io.rs`（保護する名前に `OPENAI_API_KEY`）、`scripts/llm-smoke.sh`。言語・型・ABI・プロトコルの `v` は変えない。
- **破壊的変更:** なし（`openai` は今は未知の値で `Err(kind="provider")`）。`env("OPENAI_API_KEY")` が `None` になるのは、0.2.0 で入れたばかりの `env` の範囲の変更。
- **更新する文書:** `docs/design/ai-sdk.md`（8.1 の選択、8.3 の proxy、11 章の環境変数）、`docs/guide/ai-sdk.md` と英訳（手元のモデルで動かす手順、`max_cost_usd` が止まること）、`docs/security.md` と英訳（キー、`http` はループバックだけ、保護する名前）、`docs/guide/reference.md`、用語集、CHANGELOG、CLAUDE.md のコマンド例、ADR 一覧と未決定事項 10 の欄。
- **見直す条件:** 互換サーバーの差で `malformed provider response` の報告が複数来たら、論点 6 の吸収の範囲を広げる。費用の上限を使いたい声が出たら論点 7 の案C。OpenAI が Chat Completions を廃止に向けたら、Responses API の adapter を別の ADR で決める。
