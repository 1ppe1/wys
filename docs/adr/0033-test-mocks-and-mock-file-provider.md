# ADR-0033: テストのモックと本番を 1 つのファイルに書く、ファイルのモック（`mock:`）、モデルなしの記録

- **状態:** Accepted（2026-12-09、ユーザーが承認）
- **日付:** 2026-12-07
- **関連:** AI-002、AI-008、AC-009、DX-001、NFR-004、未決定事項 10、ADR-0022（論点 10 のモック）、ADR-0023（論点 1・2 のプロバイダとプロトコル）、ADR-0025（論点 6〜11 の記録・再生・評価ケース）、`docs/design/ai-sdk.md` 8 章・11 章、`docs/plans/0.2.0.md` T1・T2、1ppe1/wys#20、1ppe1/wys#22

## 背景

0.1.x で agent の例（`examples/agents/`）を書いたとき、次の 2 つで詰まった。

1. **同じファイルをテストと本番の両方で動かす書き方が分からない**（1ppe1/wys#20）。
   - `llm_mock_push` を使うプログラムに `WYS_LLM_PROVIDER` を設定すると、実行時エラーになる（テストの応答が本番の呼び出しに化けないようにするため。ADR-0022 論点 10）。
   - 2026-12-07 に確かめたこと:
     - `llm_mock_push` を `test_*` の中にだけ書けば、1 つのファイルが `wys test`（既定のモック）と `wys run`（`replay:` や実際のプロバイダ）の両方で動く。`wys test` はテスト関数ごとに別のプロセスで動き、`main` を呼ばないから。
     - ただし、`WYS_LLM_PROVIDER` を export したシェルで `wys test` を回すと、`llm_mock_push` が実行時エラーになって、すべてのテストが失敗する。`wys test` は開発者の環境変数をそのまま子プロセスに渡す。`wys eval` は AI Runtime の変数を外している（ADR-0025 論点 11）。
   - この書き方は文書にもなっていない。
2. **再生用の記録を、実際のモデルなしに作れない**（1ppe1/wys#22）。
   - 記録（`WYS_LLM_RECORD`）は、プロバイダとの実際のやり取りからしか作れない。
   - 例の記録は、テスト用の `cmd:` のプロバイダ（`crates/wys_cli/tests/fake_provider.sh`）に応答を並べて作った。このスクリプトは利用者向けではない。

決めること:

1. テストのモックと本番を 1 つのファイルに書く、推奨の書き方。
2. `wys test` が、開発者の環境の AI Runtime の変数をどう扱うか。
3. 応答をファイルから読むモックを足すか。足すなら、その名前・形式・安全側の性質。
4. モデルなしの記録の作り方（副コマンドを足すか）。
5. `wys eval --record` との関係。

## 選択肢

### 論点 1・2（テストと本番）

- **案A: 書き方を決めて文書にし、`wys test` から AI Runtime の変数を外す。**
  - 利点: 言語にも組み込みにも何も足さない。テストがネットワークに出ない方向の変更。
  - 欠点: `wys test` の挙動が変わる（環境のプロバイダでテストを回していた人がいれば、壊れる）。
- **案B: 現在のプロバイダを読む組み込み（`llm_provider() -> str` など）を足す。**
  - 利点: `main` の中で「モックなら積む」と分岐できる。
  - 欠点: テスト用のコードが本番の経路に混ざる。分岐を誤ると、本番でモックの応答を積もうとする（実行時エラーにはなるが、書き方として勧められない）。
- **案C: いまのまま（文書だけ足す）。**
  - 利点: 変更が最小。
  - 欠点: プロバイダを export したシェルで `wys test` が全滅する罠が残る。

### 論点 3・4（ファイルのモックと記録）

- **案D: `WYS_LLM_PROVIDER=mock:<path>`。** ランタイムがファイルから応答を 1 行ずつ読む。子プロセスもネットワークも使わない。`WYS_LLM_RECORD` と組み合わせれば、モデルなしに記録を作れる。
- **案E: 副コマンド `wys record <program> <replies.jsonl>`。**
  - 利点: 目的が名前から分かる。
  - 欠点: 実行の経路が 1 つ増える。案D の環境変数 2 つで同じことができる。
- **案F: `fake_provider.sh` を利用者向けに文書化する。**
  - 利点: 実装が要らない。
  - 欠点: シェルスクリプトと `cmd:` の子プロセスに頼る。Windows を除いても、環境による差が出やすい。

## 決定

**案A と案D を採る。** 案B・案C・案E・案F は採らない（理由は選択肢の欠点のとおり）。

| 論点 | 決定（推奨） | 理由 |
|---|---|---|
| 1. 推奨の書き方 | テストの応答は `test_*` の中で `llm_mock_push` し、`main` には書かない。`main` は本番の経路だけを書く。`wys test` は既定のモックで、`wys run` は環境のプロバイダ（`replay:`・実際のプロバイダ・`mock:`）で動く。`docs/guide/ai-sdk.md` に「テストの書き方」の節を足し、例（`examples/agents/`）もこの形にする | 言語の追加なしに 1 つのファイルで両方が書ける（確かめ済み） |
| 2. `wys test` の環境 | `wys test` の子プロセスから **`WYS_LLM_` で始まる変数（プロバイダ・モデル・proxy・記録）を外す**（`wys eval` の `is_ai_env` と同じ判定）。`WYS_APPROVAL` / `WYS_CAPABILITIES` / `WYS_AUDIT` / `WYS_TRACE` などは残す（承認や権限の経路をテストで確かめられるように）。`wys eval` は今のまま（すべての AI Runtime の変数を外し、自分で設定する）。`wys eval` は自分で子プロセスを起こしていて `wys test` の経路を通らないので、影響しない | テストがネットワークに出ず、費用もかからない。開発者のシェルの設定でテストの結果が変わらない |
| 3. ファイルのモック | **`WYS_LLM_PROVIDER=mock:<path>`**。`<path>` は応答の JSON 行のファイル（`docs/design/ai-sdk.md` 8.2 の応答の 1 行と同じ形。`cmd:` のプロバイダが返す行と同じ）。`replay:` と同じく、最初の LLM の呼び出しでファイルを全部読み、空の行を除いて数えた n 行目を、n 回目の呼び出しに返す。1 行の上限は 16 MiB。各行に任意の `latency_ms`（整数）を書け、なければ 0。実際に待った時間ではなくこの値を経過時間と記録に入れる（ランタイムの中のモックと同じく 0〜1 日に丸める）。そのため記録は実行ごとに変わらず、タイムアウトの検査も書ける。パスはプロセスの作業ディレクトリからの相対か絶対。分岐は `replay:` と同じ場所（`provider_step_inner`）に置く | `cmd:` の応答と同じ形なので、`fake_provider.sh` の応答の一覧をそのまま使える。子プロセスを起こさないので、環境に左右されない |
| 4. `mock:` の安全側の性質 | (a) `mock:` は明示したときだけ有効で、未設定の既定（ランタイムの中のモック）と実際のプロバイダの挙動は変えない。(b) `mock:` のもとでも `llm_mock_push` は実行時エラー（プロバイダが設定されていれば常に拒む、の規則のまま）。(c) ファイルの応答も、ほかのプロバイダの応答と同じ検査を通す（ツールの一覧 → Capability → 予算 → 承認、出力のスキーマ、`usage`、1 行 16 MiB）。(d) 壊れた行は `Err(kind="provider")`、ファイルが読めなければ `Err(kind="provider")`、尽きたら `Err(kind="mock_exhausted")`。パニックにしない。(e) 記録のヘッダの `provider` は、ランタイムの中のモックと同じ `mock`（ADR-0025 論点 6 の既存の値。2 つは区別しない）。いまの実装は `mock:<path>` を `unknown` と書くので直す | モックの応答で権限の検査を飛ばせると、テストで確かめた性質が本番と違ってしまう。(e) は、記録を見た人が実際のモデルの出力と取り違えないように |
| 5. モデルなしの記録 | 副コマンドは足さない。`WYS_LLM_RECORD=r.jsonl WYS_LLM_PROVIDER=mock:replies.jsonl wys run p.wys` で作る。手順を `docs/guide/ai-sdk.md` と `examples/agents/README.md` に書き、`fake_provider.sh` への言及を外す | 環境変数 2 つで足りる。需要が出たら副コマンドを足す（見直し条件） |
| 6. `wys eval --record` との関係 | 変えない。`--record` は環境の `WYS_LLM_PROVIDER` を残すので、`WYS_LLM_PROVIDER=mock:<path> wys eval --record <dir>` でモデルなしに記録し直せる。ただし、ケースのすべてのテストが同じ応答のファイルを 1 行目から読む（テストごとに別のプロセスなので）。テストごとに応答を分けたいときは、テストを分けたケースにする | `--record` に応答のディレクトリの約束（`replies/<test>.jsonl`）を足すのは、需要が出てから |
| 7. 範囲外 | 現在のプロバイダを読む組み込み（案B）、`wys record`（案E）、順序に依存しない応答の選び方（要求の内容で応答を選ぶ）、`wys test` で `mock:` を使う設定 | 0.2.0 の範囲を小さく保つ |

## 影響

- **変わる挙動（破壊的）:** `wys test` が `WYS_LLM_*` を子プロセスに渡さなくなる。CHANGELOG の「変更」と `docs/stability.md` に書く（0.y を上げる版なので許される。ADR-0029）。
- **新しいもの:** `WYS_LLM_PROVIDER` の値 `mock:<path>`（記録のヘッダの値は既存の `mock`）。新しいエラーコードはない。`LlmError.kind` の値も増えない（`provider` と `mock_exhausted` を使う）。
- **実装の場所:**
  - `crates/wys_runtime/src/ai.rs`: `provider_kind`、`provider_step_inner` の分岐（`replay:` の隣）、`mock:` の読み出しの状態、未知の値のときの文言（`use anthropic, cmd:<path>, mock:<path> or replay:<path>`）。
  - `crates/wys_cli/src/main.rs`: `wys test` の子プロセスの環境。
- **テスト（先に書く）:**
  - e2e: `one_file_tests_with_mock_and_runs_with_replay` と `wys_test_ignores_provider_env`（`WYS_LLM_PROVIDER=cmd:/nonexistent` でも `wys test` が通る）。
  - Conformance `tests/conformance/ai/mock_file_*.wys`: テキストの応答、ツールの往復、尽きる、壊れた行、`llm_mock_push` が拒まれる、一覧にないツールが `denied` になる、予算。
  - e2e: `mock_file_record_then_replay`（`mock:` で記録し、`replay:` で同じ出力と監査になる）。
- **更新する文書:**
  - `docs/design/ai-sdk.md`（8.1 の表、11 章、19 章）、`docs/guide/ai-sdk.md`、`docs/guide/reference.md`（環境変数）、`docs/stability.md`、`docs/security.md`（2.1 のプロバイダの一覧）、`docs/test-plan.md`（`fake_provider.sh` での記録の作り直しの手順を `mock:` に）。
  - 英訳（`docs/en/ai-sdk.md`、`docs/en/stability.md`）、用語集、CLAUDE.md のコマンド例。
  - ADR 一覧: ADR-0022 論点 10、ADR-0025 論点 6〜11 にこの ADR が足すことを記す（どちらも Accepted なので書き換えない）。
- **見直す条件:**
  - `wys test` で環境のプロバイダを使いたいという要望が出たとき（専用の変数を検討する）。
  - 要求の内容で応答を選ぶモックの需要が出たとき。
  - `wys record` の需要が出たとき。
