# HEARTH

**여러 팀의 Agent를 한 플랫폼에서 실행·격리·추적하는 Agent Platform Runtime과 TUI 관제실이다.**

현재 저장소는 로컬에서 실제 실행되는 Rust 프로토타입이다. 데모 harness와 시뮬레이션 sandbox를 사용하지만, 정책 평가, 일회성 승인, 샌드박스 범위 검사, 추적, 비용 원장, 크로스 프레임워크 registry는 실제 코드로 동작한다. 실제 모델·외부 harness 연결, 웹/메신저, 다중 노드 스케줄러, 영속 DB는 다음 단계다.

## 왜 이 프로젝트인가

한 팀이 만든 Agent만 운영하면 세션·권한·비용·장애를 팀마다 따로 처리하게 된다. HEARTH는 다음 문제를 플랫폼 경계에서 해결한다.

- **하네스 런타임**: Claude Code, Codex, OpenCode, Native 프레임워크의 Agent를 같은 세션·실행 모델로 다룬다.
- **멀티테넌트 격리**: 작업 공간(workspace)별로 실행과 비용 한도를 나누고, Agent별로 파일시스템 읽기/쓰기 범위와 허용 네트워크를 다시 나눈다.
- **정책 강제**: 도구 호출마다 시스템이 Allow/Ask/Deny를 결정한다. 기본 거부, 허용 도메인만 통신, 위험한 쓰기·셸은 승인, 비밀 값은 항상 거부/마스킹한다.
- **일회성 승인**: 승인은 Agent·실행·도구·turn에 묶이고 한 번만 소모된다.
- **관측성·비용**: 실행 추적과 고정소수점 USD 비용 원장을 workspace/agent/run 단위로 남긴다.
- **크로스 프레임워크 발견**: registry에서 capability와 framework로 Agent를 찾는다.

## 실행

```sh
cargo build --workspace
cargo run -p hearth-tui
```

데모 상태는 첫 실행 시 Agent와 실행 하나를 준비하고, 파일 쓰기 승인 대기에서 멈춘다. 빈 시드로 시작하려면:

```sh
cargo run -p hearth-tui -- --empty
```

### TUI 키

| 키 | 동작 |
| --- | --- |
| `Tab` / `Shift-Tab` / `←` `→` / `1`-`8` | 화면 전환 |
| `↑` `↓` / `j` `k` / `Home` `End` | 선택 이동 |
| `n` | 선택한 Agent로 데모 실행 시작 |
| `s` / `Enter` | 선택 실행 또는 최근 활성 실행을 한 단계 진행 |
| `a` | 선택한 승인 요청 승인 (1회 소모) |
| `r` | 선택한 승인 요청 거절 |
| `x` | 선택 실행 취소 |
| `Ctrl+X` | 긴급 정지 (래치, 승인 대기 제거) |
| `b` | 긴급 정지 해제 |
| `?` | 도움말 |
| `q` / `Esc` / `Ctrl+C` | 종료 및 터미널 복원 |

화면은 Fleet, Agents/Registry, Sessions/Runs, Approvals, Policy, Sandbox, Traces, Costs 여덟 개다.

## 구조

| crate | 책임 |
| --- | --- |
| `hearth-core` | 공통 타입, ID, workspace/agent/session/run, ToolCall, PolicyDecision, Trace, Cost, Error |
| `hearth-policy` | 순수 default-deny 정책 엔진: 경로 범위·차단 목록·egress allowlist·도구별 규칙·secret 거부 |
| `hearth-runtime` | 플랫폼 상태, 시드, 데모 harness, sandbox 실행 경계, 승인 큐, 추적, 비용, 취소/e-stop, registry discovery |
| `hearth-tui` | ratatui/crossterm 기반 실제 터미널 관제실 |

의존 방향은 `hearth-tui → hearth-core + hearth-runtime`, `hearth-runtime → hearth-core + hearth-policy`다. 정책은 시간·IO·네트워크에 접근하지 않는다.

## 설계 문서

- [RDD 0001: Agent Platform Runtime](docs/rdd/0001-agent-platform-runtime.md)
- [Platform Runtime Architecture](docs/architecture/platform-runtime.md)
- [MVP 실행 계획](docs/plans/mvp-runtime-tui.md)

## 현재 한계

- `DemoHarness`는 결정론적 도구 호출 시퀀스다. 실제 Claude Code/Codex/OpenCode 프로세스나 사내 모델 연결은 없다.
- `SandboxExecutor`는 경로·도메인 범위를 실제로 거부하지만 가상 실행이다. OS 수준 격리(Landlock/seccomp/네트워크 namespace/microVM)는 아직 구현하지 않았다.
- 상태는 프로세스 메모리에만 있다. 재시작 복구용 SQLite/이벤트 로그는 다음 단계다.
- 웹·메신저 위임 UI, 인증, 멀티노드 부하 분산, credential broker의 실제 토큰 주입은 아직 없다.

이 한계를 숨기지 않고, 다음 마일스톤에서 실제 harness 어댑터와 격리 계층부터 교체한다.
