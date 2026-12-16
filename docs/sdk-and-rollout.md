# SDK 사용 경로와 출시 조건

2026-12-17 | [보관 계약](adr/0001-stage-and-observe.md) | [하네스 설계](architecture.md) | [회귀 검사](evaluation.md)

`pub`은 Rust 프로그램에서 호출할 수 있다는 뜻이다. [작업공간 설정](../Cargo.toml)의 `publish = false`는 유지한다. 여기서 다루는 예제는 로컬 경로 의존성을 사용하며 레지스트리 배포나 안정 버전 제공을 전제하지 않는다.

## 필요한 기능만 선택하는 경로

| 필요 | 진입점 | 호출자의 책임 |
| --- | --- | --- |
| 보관함 없이 영수증 대조 | [hearth-core](../crates/core/src/lib.rs)의 `Receipt::check` | 이미 신뢰하는 기준 해시 준비, 기록과 현재 상태 구분 |
| 로컬 보관함에 한 번 반영 | [hearth-runtime](../crates/runtime/src/lib.rs)의 `Store` | 신뢰하는 소유자의 검토와 결정, 오류 후 상태 재조회 |
| 별도 프로그램에서 명령 호출 | [hearth-cli](../crates/cli/src/main.rs) | 표준 입력 한도와 종료 코드 처리, 원문과 출력의 비공개 관리 |

코어는 런타임이나 CLI에 의존하지 않는다. 런타임은 코어에, CLI는 둘 모두에 의존한다. 반대 방향으로 화면이나 제공자 타입을 끌어들이지 않는다. 별도 하네스에서 과거 기록만 대조한다면 보관함을 쓰는 권한도 필요 없다.

## 독립 실행 예제: 기록만 검사하는 소비자

같은 부모 디렉터리 아래에 저장소 `work`와 별도 프로젝트 `check-core`가 있는 예다. 다른 위치에 체크아웃했다면 의존 경로만 바꾼다.

`check-core/Cargo.toml`

```toml
[package]
name = "verify-local"
version = "0.1.0"
edition = "2024"
publish = false

[dependencies]
hearth-core = { path = "../work/crates/core" }
```

`check-core/src/main.rs`

```rust
use hearth_core::{MAX_RECEIPT_BYTES, Receipt};
use std::io::{self, Read};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pin = std::env::args().nth(1).ok_or("missing trusted tip")?;
    let mut bytes = Vec::new();
    io::stdin()
        .take(MAX_RECEIPT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    let checked = Receipt::check(&bytes, &pin)?;
    println!("history only: {:?}", checked.state()?);
    Ok(())
}
```

의존성 캐시가 있는 `check-core` 디렉터리에서 실행한다. `TIP`은 영수증과 별도로 보관한 마지막 이벤트의 해시이고, `RECEIPT`는 로컬 반출본 경로다. 둘을 같은 미확인 자료에서 복사하면 대조의 의미가 없다.

```sh
cargo generate-lockfile --offline
cargo build --frozen
cargo tree --frozen --depth 2
target/debug/verify-local "$TIP" < "$RECEIPT"
```

macOS arm64와 Rust 1.100.1에서 위 예제를 독립 프로젝트로 빌드했다. 잠금 파일 생성, 빌드, 의존 트리 확인은 각각 종료 0이었다.
`hearth-core`의 직접 의존성은 `serde`, `serde_json`, `sha2`와 `thiserror`였다.

합성 메모를 승인하고 반영한 뒤 받은 `tip`과 `export` 출력으로 실행했을 때 `history only: Verified`, 종료 0이었다. 제안 해시를 대신 넣거나 영수증 뒤에 공백을 붙여 16,385바이트로 늘리면 각각 종료 1이었다.
이 값은 예제 프로그램의 종료 코드다. `hearth check`의 종료 코드나 현재 파일의 일치 여부를 뜻하지 않는다.

### 호출자와 SDK의 약속

`Receipt::state`는 마지막 사건의 상태를 읽을 뿐이다. 신뢰하지 않는 바이트는 `Receipt::check`로 전체 이력부터 검사한다. `Store::apply`의 `Ok`도 결과 기록을 돌려받았다는 뜻이지 반드시 성공했다는 뜻이 아니다. 최종 상태와 지금의 판정은 별도로 확인한다.

| 변경 축 | 원칙 | 확대 전 검사 |
| --- | --- | --- |
| Rust API | [Cargo 호환 규칙](https://doc.rust-lang.org/cargo/reference/semver.html) 적용, `0.y.z`에서 `y > 0`이면 비호환 변경 시 `y` 증가 | 별도 소비자 빌드, 오류 처리 예제, 동작 차이 검토 |
| 도구 버전 | [rust-version](https://doc.rust-lang.org/cargo/reference/rust-version.html) 선언과 실제 검사 버전 구분 | 선언한 1.100의 최초 패치와 지원 플랫폼 조합 검증 |
| 보관 형식 | DB 스키마, 영수증 버전, 정책과 계약의 식별자 분리 | 구버전 고정 벡터 검증, 미지원 버전 거절 |
| 선택 기능 | [Cargo 기능 결합](https://doc.rust-lang.org/cargo/reference/features.html) 시에도 기본 권한 유지 | 기능 조합만으로 통신·쓰기 권한이 늘면 출시 보류 |
| 외부 프로토콜 | 어댑터와 상대 구현의 버전을 따로 기록 | 이벤트 누락, 역순과 세션 변경 표본 검증 |

v1은 [고정 벡터](../crates/core/tests/contract.rs)로 타입과 필드 순서, 해시 입력을 확인한다. 임의로 JSON 키를 정렬하지 않는다. 도구가 바이트 순서나 큰 정수를 잃으면 결과를 승인 근거로 사용하지 않는다.

## 확장 순서와 비용

1. **검증용 테스트킷:** 정상·거절 영수증 쌍과 관측 판정을 공통 표본으로 관리, 실제 소유자 정보 대신 합성 자료만 사용
2. **WASM 플러그인:** [WIT](https://github.com/WebAssembly/component-model/blob/main/design/mvp/WIT.md)로 제한된 설명 입력과 반환값 정의. 파일과 통신, 승인 권한 제외. 메모리와 시간 초과, 잘못된 응답이 호스트 판정에 영향을 주면 도입 중단
3. **TypeScript:** 웹 검토기의 정수 보존과 원문 바이트 처리를 먼저 대조. Rust 검증기를 공유할 경우 [wasm-bindgen](https://wasm-bindgen.github.io/wasm-bindgen/)의 번들 크기와 초기 지연 측정
4. **Python:** 일괄 검사에서 CLI 프로세스 시작 비용이 병목일 때 [PyO3](https://docs.rs/pyo3/latest/pyo3/)와 비교. 플랫폼별 패키지 유지 비용을 감수할 근거가 없으면 CLI 유지

WIT 플러그인은 호스트에 기능을 추가하는 경계다. 브라우저에서 같은 검사 코드를 재사용하는 바인딩과 구분한다. 어느 쪽도 서명 키나 보관함 쓰기 권한을 기본으로 받지 않는다.

## CI와 운영 전제

[CI](../.github/workflows/ci.yml)는 PR과 `main` 반영을 검사한다. 표준 Ubuntu 24.04 실행기에서 저장소 읽기만 허용하고 체크아웃 자격증명을 남기지 않는다.
[GitHub 보안 지침](https://docs.github.com/en/actions/reference/security/secure-use)에 따라 [checkout v7.0.1](https://github.com/actions/checkout/releases/tag/v7.0.1)을 전체 커밋 해시로 고정했다.

[Rust 1.100.1](https://blog.rust-lang.org/2026/11/27/Rust-1.100.1/)을 설치하고 잠금 파일에 맞는 의존성을 받은 뒤 서식, Clippy, 빌드와 시험, API 문서를 검사한다. 이 설정은 공개 패키지 배포나 저장소의 브랜치 보호 설정 자체를 뜻하지 않는다.

| 추가로 검증할 항목 | 판단 자료와 중단 조건 |
| --- | --- |
| 입력 경계 | [cargo-fuzz](https://rust-fuzz.github.io/book/cargo-fuzz.html)로 크기를 제한한 합성 자료만 검사. 패닉이나 상한 위반이 있으면 표본 고정 후 수정 |
| 동시성 | [Loom](https://docs.rs/loom/latest/loom/)으로 작은 상태 전이의 순서 탐색. DB와 파일의 실제 중단 시험은 별도 유지 |
| 운영 지표 | 지연, 미확정 시간, 경합과 대기열 추적. 원문·경로와 실행 ID의 지표 라벨 사용 금지 |
| 복구 | 쓰기를 멈춘 격리 사본에서 이력과 대상, 기준 해시 대조. 식별 정보가 달라진 보관함에 과거 동의 승계 금지 |
| 이전 | 원본 보존, 새 버전의 읽기 검증과 되돌리기 연습 후 전환. 실패 시 새 쓰기 중단과 원본 재검토 |
| 설치 | 새 환경에서 의존성 준비와 첫 보관, 검증, 제거 후 자료 보존 확인. 지원 OS별 실패 결과 공개 |

현재 DB의 `user_version`은 1이다. [연결 코드](../crates/runtime/src/journal.rs)는 지원하지 않는 저장 형식을 자동으로 바꾸지 않는다. 단순 디렉터리 복사는 하드 링크, 경로와 inode를 보존하는 복원 절차가 아니다. 복구 도구와 전원 장애 내구성을 보장하지 않는다.

## 공개와 배포의 구분

[저장소 공개와 라이선스 부여](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/licensing-a-repository)는 별도 결정이다. 짧은 고지 조건을 우선하면 [MIT](https://spdx.org/licenses/MIT.html), 명시적 특허 조항까지 고려하면 [Apache-2.0](https://spdx.org/licenses/Apache-2.0.html)을 검토한다. 이 문서는 어느 조건으로도 권리를 부여하지 않는다.

배포 전에는 권리자의 결정과 종속성 고지, 패키지 이름, 서명·검증 절차 및 이전 버전 대응을 확인한다. [비공개 보안 신고](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/report-privately) 경로를 확인하기 전에는 민감한 재현 자료를 공개 이슈에 올리지 않는다.

외부 자료 확인일: 2026-12-17
