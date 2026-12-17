# MVP 실행 계획. 로컬 Runtime + TUI Control Room

2026-12-17 | [RDD](../rdd/0001-agent-platform-runtime.md) · [아키텍처](../architecture/platform-runtime.md)

## 이번 마일스톤의 목표

실제 터미널에서 실행되는 TUI로 아래 흐름을 끝까지 보여준다.

1. 여러 workspace와 프레임워크 Agent가 registry에 있다.
2. `n`으로 실행을 시작하면 데모 harness가 도구 호출을 제안한다.
3. 정책이 허용한 읽기/허용 도메인은 자동 통과하고, 쓰기는 승인 대기로 멈춘다.
4. 승인 `a`하면 정확히 한 번 실행되고, 같은 승인을 다시 누르면 거부된다.
5. 허용하지 않은 외부 도메인은 정책이 막고 추적에 남는다.
6. 비용이 workspace/agent 원장에 쌓이고, 실행이 완료·취소·긴급 정지로 끝난다.
7. TUI의 Traces/Policy/Sandbox/Costs 화면에서 무엇이 왜 막혔는지 확인할 수 있다.

## 완료 상태 (현재 저장소)

- `hearth-core`, `hearth-policy`, `hearth-runtime`, `hearth-tui` 빌드/테스트 통과.
- `hearth-tui`가 `ratatui 0.30.2` + `crossterm`으로 실제 터미널에서 동작한다.
- TUI 키보드 조작·도움말·종료 시 터미널 복원.
- 단위 테스트: 정책 우회 차단, 승인 일회성, 샌드박스 범위, 추적, 비용, discovery, 취소/e-stop, TUI 렌더.

## 검증 명령

```sh
export PATH="$PWD/.local/toolchain/bin:$PATH" CARGO_HOME="$PWD/.local/cargo" TMPDIR="$PWD/.local/tmp"
cargo fmt --all -- --check
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo test --offline --workspace
cargo build --offline -p hearth-tui
cargo run -p hearth-tui
```

## 다음 스프린트

### 1. 실제 하네스 어댑터 (1~2주)

- Claude Code/Codex/OpenCode의 헤드리스 스트림을 공통 이벤트로 정규화하는 어댑터 인터페이스.
- 하네스 permission prompt와 플랫폼 정책을 분리해, 도구 호출은 항상 플랫폼 승인/정책을 거치게 한다.
- 어댑터 계약 테스트: 승인 대기 중 중단, 늦은 결과, 출력 폭주 시 backpressure.

### 2. 실제 격리 (1~2주)

- workspace별 컨테이너 또는 microVM, Agent별 파일시스템 마운트와 네트워크 namespace.
- Linux Landlock/seccomp, macOS는 VM/샌드박스 백엔드. 강제 불가 환경은 fail closed.
- 경로 탈출·심링크·Docker socket·SSH 소켓·허용 도메인 경유 유출 적대 시나리오.

### 3. 영속성과 복구 (1주)

- SQLite WAL 이벤트 로그와 체크포인트. 승인 대기·intent 상태 복구.
- 승인 소모와 실행 의도의 원자적 기록. 재시작 후 중복 실행 0건.
- 취소·타임아웃·자원 회수·좀비 프로세스 정리.

### 4. 관측성과 비용 (1주)

- 실행/도구/승인 이벤트를 trace ID와 함께 저장, OpenTelemetry export 선택.
- workspace·agent·run·모델별 토큰/비용 집계와 budget 서킷브레이커.
- 실패 원인(“정책 차단”, “sandbox 거부”, “승인 거절”, “예산 초과”) 표준 태그.

### 5. 웹·메신저 위임 표면 (1~2주)

- Control Plane API(REST/WS)와 RBAC/인증.
- 비개발자용 웹 승인 화면, Slack/메신저 승인 카드.
- 승인 요청에 정확한 도구 인수, 경로/도메인, 정책 근거, 만료 시각을 표시.

### 6. 크로스 프레임워크 연결 (1주)

- registry 카드에 capability/framework/버전/권한 요약.
- ACP/MCP/A2A 중 맞는 프로토콜로 Agent 간 작업 인계.
- 연결 실패와 권한 거부를 동일 추적 형식으로 남긴다.

## 측정 기준

- 정책 우회 성공 0건, secret 노출 0건, 승인 중복 실행 0건
- 승인 대기 중 재시작 복구 성공률 목표 99% 이상
- p95 TUI 기동 지연 250ms 이하, 유휴 RSS 64MiB 이하 (로컬 릴리스 빌드 기준)
- 비용 원장 오차 0 (고정소수점)
- discovery 질의 정확도 100% (capability/framework 조합)

## 하지 않을 것

- 모델 자체 학습·파인튜닝
- 완전한 엔터프라이즈 SSO/감사 컴플라이언스 제품화
- 현재 단계에서 웹 UI 전체를 TUI보다 먼저 만드는 일

TUI는 관제실이고, 플랫폼 코어와 격리·정책·관측이 제품의 중심이다.
