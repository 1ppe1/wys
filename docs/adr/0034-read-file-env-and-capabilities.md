# ADR-0034: ファイルと環境変数を読む組み込み（`read_file` / `env`）と、`fs` / `env` の Effect・Capability

- **状態:** Accepted（2026-12-09、ユーザーが承認）
- **日付:** 2026-12-07
- **関連:** AI-004、AI-009、LANG-006、NFR-001、NFR-005、NFR-007、未決定事項 5・7（初期標準ライブラリ範囲の一部）、ADR-0013（`Result`）、ADR-0014（論点 1 の Effect の種類）、ADR-0023（論点 7 の Capability の名前と既定）、ADR-0024（論点 13 の見送り）、`docs/design/ai-sdk.md` 7.2、`docs/security.md` 3 章、`docs/plans/0.2.0.md` T3、1ppe1/wys#21

## 背景

agent の例（`examples/agents/extract`）は、入力の文面をコードに埋め込むしかなかった。外から値を受け取る組み込みは `arg(i)` / `arg_count()` だけで、ファイルの中身も環境変数も読めない（1ppe1/wys#21）。

これまでの ADR は、ファイルの組み込みを入れるときに Effect と Capability の名前を足す、としてきた（ADR-0014 論点 1・12、ADR-0023 論点 7・20・21、ADR-0024 論点 13）。

制約:

- **`io` は実行時に強制していない**（`docs/security.md` 3 章）。`print` / `arg` は静的な検査（`uses io`）だけで、`WYS_CAPABILITIES` から `io` を外しても動く。実行時に強制しているのは `llm` / `python` / `exit`。
- agent の Capability の既定は `io, llm`（ADR-0023 論点 7）。
- API キーは proxy だけが読み、生成した実行ファイルの中の値やログには入れない（NFR-005、ADR-0023）。
- 外から来る値は信頼しない。構造を持つ値は `parse_json` → `Unknown` → `validate[T]` で検査する（ADR-0021）。

決めること:

1. 組み込みの名前と型。
2. Effect と Capability。既存の `io` に含めるか、新しい名前にするか。
3. 実行時に強制するか。拒否したときの結果。
4. 失敗の表し方と上限。
5. 秘密情報（API キー）の扱い。
6. 保証の範囲（何を保証し、何を保証しないか）。

## 選択肢

### 案A: `io` に含める

- 利点: 名前が増えない。agent の既定（`io, llm`）のまま読める。
- 欠点: `io` は実行時に強制していないので、ファイルを読む権限を実行時に縛れない。agent の既定に `io` が入っているので、LLM がパスを決めるツールが、明示していない権限でファイルを読める。

### 案B: 新しい `fs` と `env` を足し、実行時に強制する

- 利点: `llm` / `python` / `exit` と同じ規則で、静的な検査（`uses` ⊆ `capabilities`、E1405）と実行時の検査の両方が働く。agent が明示しない限り読めない（最小権限）。
- 欠点: Effect と Capability が 2 つ増える。利用者は `uses fs` などを書く必要がある。

### 案C: 階層的な名前（`fs.read` など）

- 利点: 将来の書き込み（`fs.write`）と区別できる。
- 欠点: ADR-0014 論点 12 で見送った階層的な名前が要る。0.2.0 では読み取りしか入れないので、まだ要らない。

ADR-0014 論点 1 は「`console` / `env` のように細かく分ける」を退けたが、それは実行時に強制しない Phase 1 の静的な注釈としての判断だった。ここで `env` を分けるのは、実行時に強制する名前が要るから（`io` は強制していない）。

### 案D: `env` を 0.2.0 に入れず、`read_file` だけにする

- 利点: 判断が 1 つ減る。
- 欠点: 設定（モデル名、入力のディレクトリなど）を渡す手段が `arg` だけになる。

## 決定

**案B を採る。** 案A は実行時に縛れないので採らない。案C は書き込みを入れるときに見直す。案D（`env` を外す）は採らない（ユーザーの判断、2026-12-09）。

| 論点 | 決定（推奨） | 理由 |
|---|---|---|
| 1. 組み込み | `read_file(path: str) -> Result[str, IoError]`、`env(name: str) -> str \| None` | 1ppe1/wys#21 の範囲。書き込み・一覧・ネットワークは入れない |
| 2. Effect / Capability | 新しい **`fs`**（`read_file`）と **`env`**（`env`）。`io` に含めない。名前は Effect と Capability で同じ（ADR-0023 論点 7 の規則のまま） | 実行時に強制できる名前にする（案A の欠点） |
| 3. 実行時の強制 | 入口（`wys_read_file` / `wys_env`）で、現在のコンテキスト（agent の中ならその agent、外なら根）の Capability を検査する。拒否は、`read_file` が `Err(IoError(kind="denied"))`、`env` が**実行時エラー**（終了コード 101、`capability env is not granted`。`exit` と同じ）。どちらも監査 `capability_denied`（`detail` は既存と同じ `capability fs is not granted` / `capability env is not granted`。パスや変数名は入れない。ADR-0023 論点 16）。agent の本体が直接 `read_file` を呼び、`uses fs` はあるが `capabilities` に `fs` がない場合は、コンパイルは通り（E1406 は `capabilities` ⊆ `uses` だけを見る）、実行時に拒否される。これは `python` と同じ形で、テストもこの形で書く。警告を足すかは見送る | `llm` / `python` / `exit` と同じく、拒否が見える失敗になる。`env` の拒否を `None` にすると、プログラムが黙って既定値に落ち、権限を外されたことに気付かない（代替案として退けた） |
| 4. agent の既定 | `io, llm` のまま。`fs` / `env` は `capabilities` に明示したときだけ | 最小権限。既存の agent の挙動を変えない |
| 5. 根のコンテキストと配備時 | 根（`main` など agent の外）は、すべての Capability ∩ `WYS_CAPABILITIES`。未設定なら `fs` / `env` も使える。`WYS_CAPABILITIES=io,llm` のような既存の設定では、`fs` / `env` は外れる（未知の名前は無視 = 縮小、の規則と同じ向き） | 配備時に広げられない、の規則を保つ |
| 6. 戻り値の型 | `str`（`Unknown` にしない） | 中身は文字列のデータで、そのまま使えるのは文字列としてだけ。構造を読むなら `parse_json` → `Unknown` → `validate[T]` の既存の道を通る |
| 7. 失敗 | `Result`（ADR-0013）。`IoError = {kind: str, message: str}`。`kind` は `not_found` / `permission` / `invalid_utf8` / `too_large` / `denied` / `other` | `LlmError` / `PyError` と同じ形 |
| 8. 上限と読み方 | ファイルは**ブロックしない形で開き**（`O_NONBLOCK`。書き手のいない FIFO は普通に開くと open の時点で止まるため）、開いた記述子で種類を確かめて、通常のファイル以外（ディレクトリ、FIFO、デバイスなど）は `Err(kind="other")`。通常のファイルでは `O_NONBLOCK` は読み取りに影響しない。サイズの報告には頼らず、16 MiB + 1 バイトまで読んで、超えたら `Err(kind="too_large")`（`/proc` のようにサイズを 0 と報告するファイルでも上限が効く）。不正な UTF-8 は `Err(kind="invalid_utf8")`（置き換えない）。相対パスはプロセスの作業ディレクトリが基準。NUL を含むパスは `Err(kind="other")` | メモリを使い切らない。単一スレッドのランタイムを FIFO で止めない（ADR-0020）。中身を黙って変えない |
| 9. API キーの名前 | proxy が読むキーの名前（`ANTHROPIC_API_KEY`。ほかのプロバイダを足すならその名前も）は、Capability があっても `env` が `None` を返し、監査 `capability_denied`（`detail` は `protected name`）を残す。**これは事故を減らすための拒否で、保証ではない**（論点 10） | プログラムがうっかりキーをプロンプトや出力に入れる経路を、よくある形で塞ぐ |
| 10. 保証の範囲 | `fs` と `env` は全部か無しかで、範囲は絞らない。保証しないこと: (a) `fs` を持てば、そのプロセスが読めるファイルは何でも読める（認証情報のファイル、`.env`、Linux の `/proc/self/environ` を通した環境変数とキーを含む）。(b) `env` を持てば、論点 9 の名前以外の環境変数（`cmd:` のプロバイダや他のサービスのキーを含む）は読める。(c) 読んだ値をプロンプトに入れれば、記録（`WYS_LLM_RECORD`）とトレースの本文（`WYS_TRACE_CONTENT=1`）に残る。`docs/security.md` 3 章にこの 3 点と「`fs` はサンドボックスではない」を書き、2.5 の「キーは現れない」を「proxy 以外のランタイムのコードはキーを読まない」に狭める。文書の例は「`main` で読んで、文面を agent に渡す」形にし、パスをモデルが決めるツールには `approval="required"` を勧める | 保証できないことを保証と書かない |
| 11. 名前の衝突 | `read_file` / `env` という名前の利用者の関数と、`IoError` という名前の利用者の型は、組み込みと衝突する（既存の組み込みと同じ扱い）。`env` という名前のローカル変数は引き続き使えることをテストで確かめる | 0.y の破壊的変更として CHANGELOG と `docs/stability.md` に書く |
| 12. 範囲外 | ファイルの書き込み・一覧・削除、ネットワーク、パスの許可リスト（`WYS_FS_ROOT` など）、環境変数の許可リスト（`WYS_ENV_ALLOW` など）、`env` の一覧、バイト列の読み込み、非同期の I/O、agent の本体の直接の呼び出しに対する警告 | 0.2.0 の範囲を小さく保つ。許可リストは見直し条件 |

## 影響

- **新しいもの:**
  - 組み込み `read_file` / `env`、型 `IoError`。
  - Effect と Capability の `fs` / `env`。Effect は 4 つから 6 つになる（`crates/wys_typeck` と `crates/wys_ir` の `Effect`、ランタイムの Capability のビット）。
  - 新しいエラーコードはない。E1102 / E1405 / E1406 / W0203 が新しい名前でも働く。
  - ADR-0024 論点 3 の「Effect の集合は 4 ビット」は 6 ビットになる（`Effect::ALL`）。ランタイムでは `CAP_ALL`、`cap_name`（未知のビットを `llm` と書くので、`fs` / `env` を足さないと監査が誤る）、`deployed_caps_from` を更新する。
- **変わる挙動（破壊的）:** 利用者の関数の名前 `read_file` / `env` と型の名前 `IoError` が使えなくなる。CHANGELOG と `docs/stability.md` に書く。
- **記録の再生との関係:** 読んだ値がプロンプトに入ると要求の指紋が変わるので、ファイルや環境変数を変えると `replay:` は `differs` で失敗する（意図どおり。再生は同じ入力で使う）。
- **`wys test` との関係:** ADR-0033 で `wys test` は `WYS_CAPABILITIES` を残すので、`WYS_CAPABILITIES=io,llm` を export したシェルでは `fs` / `env` を使うテストが拒否される（配備時の縮小の規則どおり）。
- **実装の場所:**
  - `crates/wys_typeck`（`Effect`、`builtin_effects`、組み込みの表）と `crates/wys_ir`。
  - `crates/wys_lower` と `crates/wys_backend`（呼び出し）。
  - `crates/wys_runtime`（入口、Capability の集合、監査）。
  - `wys explain` の出力、LSP のホバー、VS Code の文法（`uses` の後の名前）。
- **テスト（先に書く）:**
  - 実行結果: `lang/read_file_*`（成功、ない、不正な UTF-8、大きすぎる、ディレクトリ、書き手のいない FIFO が止まらずに `Err` になる）、`lang/env_*`（ある、ない、キーの名前は `None`、`env` という名前のローカル変数）。テストのファイルのパスは `# expect-env:` で渡す。
  - 型の検査: `types/E1102_fs_*`（`uses pure` のツールが補助関数を経由して `read_file` を呼ぶ）、`types/E1405_fs`、`types/W0203_fs`。
  - 実行時の強制: `ai/fs_capability_denied`（`fs` のない agent の本体からの呼び出しと、`WYS_CAPABILITIES=io,llm` の根）、`ai/env_capability_denied`（終了コード 101）。
  - explain と LSP のスナップショット。戻り値はヒープの値なので、生存オブジェクト数 0 を確かめる。
- **更新する文書:**
  - `docs/security.md`（1 章の表、2.1、2.5、3 章）、`docs/stability.md`、`docs/guide/reference.md`、`docs/design/ai-sdk.md` 7.2。
  - `docs/spec/grammar.ebnf`（必要なら）、用語集、`docs/test-plan.md`、英訳。
  - ADR 一覧: ADR-0014 論点 1、ADR-0023 論点 7、ADR-0024 論点 13 にこの ADR が足すことを記す（どれも Accepted なので書き換えない）。未決定事項 7 の欄に「初期標準ライブラリ範囲の一部（ファイルと環境変数の読み取り）」と記す。
- **見直す条件:**
  - ファイルの書き込みを入れるとき（案C の階層的な名前を検討する）。
  - パスや環境変数の許可リストの要望が出たとき。
  - `io` を実行時に強制するとき（`env` を `io` に戻すかを含めて）。
