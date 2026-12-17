# Agent Platform Runtime Architecture

2026-12-17 | [RDD 0001](../rdd/0001-agent-platform-runtime.md) · [MVP 계획](../plans/mvp-runtime-tui.md)

## 1. 한 문장

여러 팀의 Agent를 **같은 실행 경계**에서 돌리기 위해, 플랫폼이 정책·샌드박스·승인·세션·관측·비용·registry를 소유하고, 하네스(Claude Code, Codex, OpenCode, Native)는 교체 가능한 실행 어댑터로 둔다.

## 2. 두 평면과 하나의 관제면

```text
┌────────────────────────── TUI / Web / Messenger / API ──────────────────────────┐
│                  Control Room: observe, approve, policy, cost                   │
└───────────────────────────────────┬─────────────────────────────────────────────┘
                                    │ commands / queries
┌───────────────────────────────────▼─────────────────────────────────────────────┐
│ Control Plane (platform-owned)                                                  │
│ workspace · team · agent registry · session/run · policy · approval · quota     │
│ credential broker · budget/cost ledger · trace/audit · discovery                │
└───────────────┬───────────────────────────────────────┬─────────────────────────┘
                │ start/step/approve/cancel             │ policy + sandbox profile
┌───────────────▼──────────────────────┐   ┌────────────▼────────────────────────┐
│ Execution Plane                      │   │ Enforcement Boundary                │
│ Harness adapters                     │   │ Policy engine (pure default-deny)   │
│  · Claude Code · Codex · OpenCode    │   │ Sandbox executor (FS/net scope)     │
│  · Native Rust harness               │   │ Credential broker / egress proxy    │
│ worker supervisor · durable session  │   │ MCP gateway · tool schema hash      │
│ sandbox orchestrator                 │   │                                     │
└──────────────────────────────────────┘   └─────────────────────────────────────┘
```

### Control Plane 책임

- **Workspace/Team**: 테넌트 경계, 비용 한도, 격리 루트.
- **Agent Registry**: 이름, 프레임워크, capability, 샌드박스 프로필. 다른 프레임워크의 Agent를 발견·연결할 수 있는 카드.
- **Session/Run**: 세션은 대화·기억·스킬의 단위, 실행은 목표 하나의 시도. Agent가 읽은 내용은 승인·검증된 결과와 메타데이터만 세션 context에 남기고 원시 도구 입출력은 로그/저장소로 분리한다.
- **Policy**: 도구 호출마다 Allow/Ask/Deny를 결정. 규칙 ID와 이유를 남긴다.
- **Approval**: 실행·Agent·도구·turn에 묶인 일회성 결정. 승인 전에는 부작용이 없다.
- **Cost/Quota**: 고정소수점 USD 원장. workspace와 Agent 한도 중 더 낮은 쪽에서 멈춘다.
- **Observability**: 실행 시작, 도구 결정/결과, 승인/거절, 종료 상태를 순번 있는 이벤트로 기록한다. 웹/메신저 UI는 이 이벤트를 읽어 “어디서 막혔나”를 보여준다.
- **Discovery**: capability/framework 질의로 registry 카드를 찾는다. 실제 A2A/ACP 연결은 어댑터 계층에서 이 카드를 사용한다.

### Execution Plane 책임

- **Harness Adapter**: 외부 하네스의 헤드리스 실행을 공통 이벤트(`Started`, `Tool`, `Approval`, `Finished`)로 정규화한다. 하네스의 permission prompt는 UX일 뿐 보안 경계로 신뢰하지 않는다.
- **Native Harness**: 사내 모델·도구에 맞춰 직접 제어하는 루프. 정책·승인·격리를 같은 계약으로 사용한다.
- **Worker Supervisor**: 실행 프로세스, 타임아웃, 취소, 재개, 좀비 정리. 세션 상태는 이벤트 로그에서 재구성 가능해야 한다.
- **Sandbox Orchestrator**: workspace별 작업공간과 Agent별 파일·네트워크 범위를 실제로 만든다. 현재 프로토타입은 범위 검사를 시뮬레이션으로 수행하고, 운영 단계에서는 Landlock/seccomp/namespace/microVM을 붙인다.

### Enforcement Boundary 원칙

1. **Default deny**: 알 수 없는 도구와 메시지는 거부한다.
2. **이중 검사**: 정책이 Allow를 반환해도 샌드박스 실행기가 독립적으로 범위를 재확인한다.
3. **승인 1회**: 승인 소모와 실행 의도가 같은 트랜잭션/이벤트 묶음에 들어가야 한다. 프로토타입은 승인 ID 소모 후 재사용을 거부한다.
4. **비밀 비노출**: Agent에게 키 원문을 주지 않는다. 프록시가 목적지·메서드에 묶인 단기 토큰을 주입하고, 우발적 비밀 패턴은 `[REDACTED]`로 마스킹한다.
5. **Fail closed**: 정책 판단 실패, 범위 확인 실패, 증거 누락은 “통과”가 아니다.

## 3. 현재 프로토타입과의 대응

| 개념 | 현재 crate/모듈 | 상태 |
| --- | --- | --- |
| 공통 계약 | `hearth-core` | 구현됨 |
| 정책 엔진 | `hearth-policy` | 구현됨, 단위 테스트 있음 |
| 데모 harness | `hearth-runtime::DemoHarness` | 구현됨(결정론적) |
| 샌드박스 실행 경계 | `hearth-runtime::SandboxExecutor` | 범위 검사 구현, OS 격리는 미구현 |
| 승인/추적/비용/취소 | `hearth-runtime::Platform` | 구현됨, 테스트 있음 |
| TUI 관제실 | `hearth-tui` | 구현됨, 8개 화면 |
| 실제 하네스 어댑터 | — | 다음 마일스톤 |
| 영속 이벤트 로그/복구 | — | 다음 마일스톤 |
| 웹/메신저 승인 | — | 다음 마일스톤 |
| Credential broker/egress proxy | 정책/마스킹 계약만 존재 | 다음 마일스톤 |

## 4. 도구 호출 흐름

```text
Harness proposes ToolCall
  → Control Plane records intent
  → PolicyEngine.evaluate(agent, call)
      ├─ Deny  → trace(Deny) → no side effect → next turn
      ├─ Ask   → ApprovalRequest(run, turn, tool, rule, expiry)
      │           → wait; approve consumes once → SandboxExecutor
      │                 ├─ scope OK  → Verified → trace + cost → next turn
      │                 └─ scope bad → fail closed, no Verified
      └─ Allow → SandboxExecutor
                    ├─ scope OK → Verified → trace + cost
                    └─ scope bad → Denied/Failed
  → Budget check (workspace & agent)
  → finish or await next turn
```

## 5. 장애·동시성·복구

- 승인 대기 중 프로세스가 재시작되어도 승인 ID와 요청 인수는 유지되어야 한다. 아직 메모리 상태이므로 영속 저장이 필요하다.
- 승인 요청은 중복 처리, 늦은 응답, 다른 실행으로의 재바인딩을 거부한다.
- 실행 의도만 남고 결과가 없으면 자동 재시도하지 않고 미확정으로 멈춘다.
- 긴급 정지는 새 실행과 승인 소모를 막는다. 진행 중 실행은 Stopped, 승인 대기는 제거한다.
- 대규모 트래픽에서는 workspace/agent별 큐와 backpressure, 노드 장애 시 이벤트 로그 기반 재개가 필요하다.

## 6. 관제면: TUI와 이후 클라이언트

TUI는 개발자·운영자가 현재 상태를 보고 승인하는 1차 관제실이다. Fleet, Agents/Registry, Sessions/Runs, Approvals, Policy, Sandbox, Traces, Costs 화면으로 구성한다. 비개발자 위임을 위해 웹과 메신저 클라이언트는 같은 Control Plane API를 소비하는 별도 표면으로 추가한다. TUI가 플랫폼 자체가 아니라 클라이언트라는 점이 중요하다.
