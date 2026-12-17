# 첫 마일스톤. 예제 실행을 터미널에서 끝까지 검증한다

[제품 설계](../architecture/tui-first.md) | [RDD 0001](../rdd/0001-tui-harness-reboot.md) | [v0.2 보관 기록](../archive/v0.2-note-store.md)

**현재는 구현 전이다.** 아래 경로, 명령과 시험은 구현할 계약이다. 완료 조건은 개발자가 실제 터미널에서 예제 실행을 시작하고, 승인 대기 중 종료했다가 돌아와 변경과 검증 결과를 확인하는 것이다.

## 범위와 예제

**v0.2 메모 보관 추상화 위에 구현하지 않는다.** 기존 `crates/core`, `crates/runtime`, `crates/cli`, `crates/harness`에 의존하지 않는다. 메모 제안, 보관함, 검사 스케줄러와 DB 스키마를 옮기지 않는다. 새 실행 모델에 맞을 때만 저널, 해시 대조, 영수증이라는 아이디어를 재사용한다.

첫 실행은 로컬 작업 공간 `demo`와 고정 모델 `ScriptedAgent`를 쓴다. 새 실행마다 전용 가상 파일 `greeting.txt`를 UTF-8 바이트 `helo\n`으로 초기화한다. 모델은 아래 호출 하나를 제안한다. 마지막 줄바꿈도 비교 대상이다.

```json
{"tool":"replace_fixture","args":{"path":"greeting.txt","before":"helo\n","after":"hello\n"}}
```

- `demo-write@1`은 이 호출만 사용자에게 묻고 나머지는 차단한다. 요청은 발급 후 5분간 유효하다. 승인 대기 중에는 가상 파일도 바뀌지 않는다.
- 실행기는 상태 디렉터리의 SQLite에 저장한 가상 파일만 갱신한다. 검증기는 저장된 결과를 다시 읽어 별도로 정한 기대 바이트 `hello\n`과 비교한다. 모델이 제시한 `after`를 정답으로 쓰지 않는다.
- 실제 저장소 쓰기, 임의 셸, 네트워크, 실계정, MCP와 ACP 연결, 상주 서비스는 제외한다. 하위 에이전트, 압축, 다중 작업자와 과금은 다음 단계로 미룬다. 화면에 가상의 사용량이나 격리 성공을 표시하지 않는다.

## 1. 패키지와 파일을 만든다

루트 `Cargo.toml`의 기존 멤버를 유지하고 아래 네 패키지를 추가한다. 새 패키지마다 `Cargo.toml`에 워크스페이스의 edition, rust-version, lints를 상속한다. 기존 `serde`, `serde_json`, `sha2`, `rusqlite`, `clap`, `tempfile`을 필요한 곳에서만 사용한다. `ratatui = "=0.30.2"`와 호환되는 `crossterm`, 셀 폭과 자소 처리를 위한 `unicode-width`, `unicode-segmentation`을 추가하고 `Cargo.lock`을 갱신한다.

아래 경로는 `crates/` 기준이다. 각 패키지의 `src/lib.rs`에서 공개 모듈을 선언한다.

| 패키지와 파일 | 구현할 타입과 책임 |
| --- | --- |
| `hearth-agent-core`의 `agent-core/src/ids.rs`, `event.rs` | `SessionId`, `RunId`, `CallId`, `RequestId`, `Envelope`, `Event`, `Command`를 정의한다. `Envelope`에 버전, 세션, 순번, 실행, 시각을 담는다. |
| `agent-core/src/state.rs`, `approval.rs`, `receipt.rs` | `SessionState`, `RunPhase`, `reduce`, `ApprovalScope`, `Decision`, `Receipt`, `EvidenceRef`를 둔다. 승인 범위에는 원본 인수 해시, 기준 파일 해시, 정책 버전, 격리 범위와 만료 시각을 포함한다. |
| `hearth-agent-harness`의 `agent-harness/src/ports.rs`, `engine.rs`, `recovery.rs` | 아래 트레이트와 `Engine::handle`, `Engine::advance`, `recover`를 구현한다. 호스트만 명령을 검증하고 호출을 시작한다. |
| `hearth-agent-local`의 `agent-local/src/journal.rs`, `schema.sql` | `SqliteJournal`에 세션별 순번, 이벤트, 체크포인트, 가상 파일, 생성물과 영수증을 보관한다. `(session_id, seq)`와 소모한 `request_id`를 각각 고유하게 만든다. |
| `agent-local/src/agent.rs`, `policy.rs`, `sandbox.rs`, `verify.rs`, `clock.rs` | `ScriptedAgent`, `DemoPolicy`, `FixtureSandbox`, `GoldenVerifier`, `SystemClock`을 각각 구현한다. |
| `hearth-tui`의 `tui/src/main.rs`, `terminal.rs` | 동명 바이너리의 `Args`, `TerminalGuard`와 실행 루프를 둔다. 터미널 스레드와 호스트를 채널로 연결하고 종료 시 복원한다. |
| `tui/src/app.rs`, `input.rs`, `view.rs` | `App`, `Screen`, `Focus`, `Action`, `map_key`, `render`를 둔다. 화면 전용 상태를 분리하고 단축키와 팔레트가 같은 명령을 보내게 한다. |
| `tui/src/screens/{mod,sessions,run,inbox,diff,evidence,controls}.rs` | 여섯 화면을 구현한다. 상세 창은 선택한 ID로 조회한다. `controls`에는 예제 정책, 가상 파일 범위와 정지 상태를 표시한다. |

의존 방향은 `agent-harness → agent-core`, `agent-local → agent-harness + agent-core`다. `tui` 라이브러리는 내부 패키지 중 `agent-core`만 사용한다. `tui/src/main.rs`가 호스트와 로컬 구현을 조립한다.

### 실행 경계

`agent-core/src/event.rs`에 `Proposal`, `Observation`, `Verdict`, `Verification`을, `state.rs`에 `Checkpoint`를 정의한다. `ports.rs`의 `Result<T>`는 `HarnessError`를 반환한다. 다음은 구현할 메서드의 최소 계약이다.

| 트레이트 | 메서드 |
| --- | --- |
| `Clock` | `now_ms(&self) -> i64` |
| `Agent` | `propose(&mut self, state: &SessionState) -> Result<Proposal>` |
| `Policy` | `evaluate(&self, proposal: &Proposal, now_ms: i64) -> Verdict` |
| `Sandbox` | `execute(&mut self, call: &Proposal) -> Result<Observation>` |
| `Verifier` | `verify(&self, result: &Observation) -> Result<Verification>` |
| `Journal` | `append(&mut self, session: SessionId, expected_seq: u64, batch: &[Event]) -> Result<Vec<Envelope>>`, `read_after(&self, session: SessionId, seq: u64) -> Result<Vec<Envelope>>`, `save_checkpoint(&mut self, point: &Checkpoint) -> Result<()>`, `load_checkpoint(&self, session: SessionId) -> Result<Option<Checkpoint>>` |

`append`는 마지막 순번이 다르면 배치 전체를 거부한다. 승인 소모와 `CallStarted`는 같은 배치에 넣는다. `FixtureSandbox`는 변경과 결과 스냅샷 저장을 한 트랜잭션에서 처리한다. `Observation`은 그 스냅샷의 참조와 해시를 반환한다. `GoldenVerifier`는 읽기 전용 연결로 해당 참조를 조회한다.

## 2. 순서대로 구현하고 각 단계에서 검증한다

각 구간은 1~2일 분량이다. 명령은 저장소 루트에서 실행한다.

| 순서와 기간 | 구현 순서 | 통과 기준과 명령 |
| --- | --- | --- |
| 1일차 | 패키지와 의존성을 등록한다. `--demo --state DIR`로 빈 세션 화면을 먼저 띄운다. `?`, 크기 변경, `Ctrl+D`와 오류 시 복원을 연결한다. | `cargo check -p hearth-tui` 후 `cargo run -p hearth-tui -- --demo --state "$(mktemp -d)"`로 터미널에 들어갔다가 정상적으로 돌아온다. |
| 2~3일차 | 이벤트와 `reduce`를 작성하고 SQLite 저널을 연결한다. `n`으로 새 실행을 시작해 계획과 제안을 기록하고 승인 대기에서 체크포인트를 저장한다. | `cargo test -p hearth-agent-core -p hearth-agent-local`로 중복 순번, 누락, 체크포인트 복구를 확인한다. 재기동해도 같은 요청이 한 건만 남는다. |
| 4~5일차 | 정책 재검사, 일회 승인, 가상 파일 변경, 독립 검증과 영수증을 차례로 연결한다. 거절, 취소, 만료, 긴급 정지와 결과 미확정을 처리한다. | `cargo test -p hearth-agent-harness -p hearth-agent-local`로 승인 시 호출 1회, 차단 시 0회, 검증 실패 시 완료 0건을 확인한다. |
| 6~7일차 | 여섯 화면, 분할 창, 좁은 폭, 명령 팔레트와 읽기 전용 재생을 완성한다. 화면별 입력과 로그 폭주를 시험한다. | `cargo test -p hearth-tui`로 두 화면 크기의 스냅샷과 재생 중 쓰기 금지를 검사한다. 아래 터미널 절차를 직접 통과한다. |
| 8일차 | 프로세스 중단 시험과 CI를 연결하고 실제 터미널 녹화를 남긴다. | 아래 전체 검사와 복구 시험을 통과하고 재현 명령, 커밋, 환경, 녹화 위치를 기록한다. |

### 회귀 시험을 둘 위치

- `crates/agent-core/tests/reduce.rs`에서 같은 입력의 결정성, 잘못된 전이 거부, 전체 재생과 부분 재생의 동일성을 확인한다.
- `crates/agent-harness/tests/approval.rs`에서 `FakeClock`과 `CountingSandbox`로 만료 1ms 전과 정확한 만료 시각을 비교한다. 인수, 기준 해시, 정책 변경과 연속 승인 입력도 각각 시험한다.
- `crates/agent-local/tests/recovery.rs`에서 임시 DB에 승인 대기, 시작만 기록된 호출, 검증 대기 상태를 각각 만든다. 다시 열었을 때 요청 유지, `Unknown` 정지, 저장된 결과만 재검증하는지 확인한다. 증거 손상과 저널 쓰기 실패도 주입한다.
- `crates/tui/tests/screens.rs`에서 ratatui `TestBackend`의 120×36과 80×24 버퍼를 `crates/tui/tests/snapshots/`와 비교한다. 고정 시각과 ID를 쓰고 한글, 긴 인수, 도움말, 실패, 목록 재정렬을 포함한다. 로그 1만 행을 보내도 취소 입력이 처리되고 최근 행 버퍼가 한도를 넘지 않아야 한다.
- `crates/tui/tests/process.rs`에서 임시 상태 디렉터리와 의사 터미널로 바이너리를 실행한다. 승인 대기에서 프로세스를 종료한 뒤 다시 열고, 재생 전후의 마지막 순번과 호출 수를 비교한다. 취소 뒤 도착한 결과로 완료가 되지 않는지도 확인한다.

## 3. 실제 터미널에서 인수 시험을 한다

```sh
cargo build --locked -p hearth-tui
state="$(mktemp -d)"
bin=./target/debug/hearth-tui
"$bin" --demo --state "$state"
```

1. `n`으로 시작한다. `2`에서 목표와 계획을 본 뒤 `3`에서 요청을 열어 인수, 정책, 만료 시각과 요청 ID를 확인한다. `4`에서 제안만 보이는지 확인하고 `Ctrl+D`로 분리한다.
2. 같은 셸에서 `"$bin" --state "$state" --resume latest`를 실행한다. 5분 안에 복귀하면 요청 ID와 기존 만료 시각이 같아야 한다. `3`에서 요청을 열고 `a`, `Enter`를 누른다. 한 번 더 눌러도 호출은 한 건이다.
3. `4`에서 실제 변경 한 줄을, `5`에서 같은 호출의 전후 해시, 검사 결과와 영수증을 확인한다. `6`에서 예제 범위를 확인하고 `Ctrl+D`로 종료한다.
4. `"$bin" --state "$state" --replay latest`로 같은 기록을 연다. 승인, 새 실행, 취소가 비활성화되어야 한다. 재생을 끝내도 이벤트와 가상 파일이 그대로여야 한다.
5. `--resume latest`로 돌아가 새 실행을 시작한다. 각각 별도 실행에서 거절(`r`, `Enter`), 취소(`x`), 긴급 정지(`Ctrl+X`)를 시험한다. 세 경우 모두 승인 전 변경이 없고 긴급 정지 후에는 새 실행도 막혀야 한다.

## 4. 완료 조건

`.github/workflows/ci.yml`의 기존 검사를 유지하고 아래 명령을 CI에서 실행한다. 화면 기대값은 사람이 변경 이유를 확인한 뒤 갱신한다.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked -p hearth-tui
```

- [ ] 깨끗한 체크아웃에서 위 명령이 통과하고 **실제 터미널에서 `hearth-tui`가 실행된다.** 화면 스냅샷만 통과한 상태는 미완료다.
- [ ] 위 인수 시험을 끝까지 수행한다. 정상 종료와 오류 후에 커서와 셸 입력이 복원된다.
- [ ] 시작 기록만 남은 호출은 자동으로 다시 실행되지 않는다. 증거 누락과 검증 실패에서 완료 표시는 0건이다.
- [ ] 합성 예제만 사용한 asciinema 원본 또는 VHS 녹화, 실행 커밋, 환경과 시험 결과를 남긴다. [RDD의 성능 및 안전성 목표](../rdd/0001-tui-harness-reboot.md)는 실제 측정한 항목에 한해 별도로 보고한다.
