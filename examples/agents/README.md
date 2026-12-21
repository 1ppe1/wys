# agent の例

実際のモデルにつないで動かせる例。どれも `main` を持つふつうのプログラムで、同じファイルにテスト（`test_*`）もある。テストの応答は `test_*` の中で `llm_mock_push` し、`main` には書かない（ADR-0033）。入力はファイルから読む（`read_file`、ADR-0034）。

| 例 | 見せること |
|---|---|
| [extract](extract/main.wys) | 型付きの抽出。請求書のファイルを読み、モデルの出力を `Invoice` として検証する（`read_file`、`llm_generate[T]`） |
| [budget](budget/main.wys) | 予算。ツールを呼び続けるモデルを、回数の上限でランタイムが止める |
| [refund](refund/main.wys) | 承認。返金のツールは `approval="required"` で、既定では実行されない。返金したかはモデルの答えではなく監査のイベントで確かめる |

テストを回す（モデルもネットワークも使わない）:

```sh
wys test examples/agents/extract/main.wys
```

実際のモデルで動かす（費用がかかる。`ANTHROPIC_API_KEY` は `wys llm-proxy` だけが読む）:

```sh
export ANTHROPIC_API_KEY=...
WYS_LLM_PROVIDER=anthropic WYS_LLM_MODEL=<モデル名> wys run examples/agents/extract/main.wys -- examples/agents/extract/invoice.txt
WYS_LLM_PROVIDER=anthropic WYS_LLM_MODEL=<モデル名> WYS_APPROVAL=prompt wys run examples/agents/refund/main.wys -- examples/agents/refund/message.txt
```

ネットワークなしで動かす（CI と同じ）:

```sh
WYS_LLM_PROVIDER=replay:examples/agents/extract/recording.jsonl wys run examples/agents/extract/main.wys -- examples/agents/extract/invoice.txt
```

`recording.jsonl` は、同じディレクトリの `replies.jsonl`（モデルの応答を手で書いたもの）を `mock:` で返して記録したもので、**実際のモデルの出力ではない**。実際のモデルでは、出力も呼び出しの回数も変わり得る（たとえば budget の例で、モデルが早く答えれば予算に届かない）。`replay:` は要求が記録と合うかを確かめる。プログラムを変えて合わなくなったら、記録を作り直す:

```sh
WYS_LLM_RECORD=examples/agents/extract/recording.jsonl WYS_LLM_PROVIDER=mock:examples/agents/extract/replies.jsonl \
  wys run examples/agents/extract/main.wys -- examples/agents/extract/invoice.txt
```

`mock:` は要求を照合しないので、承認の方針を変えた経路も同じ応答で試せる（`WYS_APPROVAL=allow WYS_LLM_PROVIDER=mock:examples/agents/refund/replies.jsonl wys run ...` で返金のツールが動く）。

---

Examples that run against a real model. Each is an ordinary program with `main`, and its tests (`test_*`) live in the same file: the tests push their replies with `llm_mock_push` inside `test_*`, and `main` never does. Inputs are read from files with `read_file`.

- `extract`: typed extraction of an invoice file into an `Invoice` record.
- `budget`: the runtime stops a model that keeps calling tools.
- `refund`: a refund tool with `approval="required"` is denied by default; the program checks the audit events, not the model's answer, to tell whether a refund happened.

Run the tests with `wys test examples/agents/<name>/main.wys` (no model, no network). Run against a real model with `WYS_LLM_PROVIDER=anthropic WYS_LLM_MODEL=<model>` (this costs money), or offline with `WYS_LLM_PROVIDER=replay:<dir>/recording.jsonl`. Pass the input file after `--`. The recordings were made by replaying the hand-written `replies.jsonl` with `WYS_LLM_PROVIDER=mock:<dir>/replies.jsonl` and `WYS_LLM_RECORD`; they are **not real model output**, and a real model may answer differently.
