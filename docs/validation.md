# H-001 검증 기록

2026-12-17 KST · 합성 텍스트와 전용 임시 보관함만 사용. 서비스 운영 데이터, 외부 모델, 결제, 배포, 실제 사용자 실험 없음.

## 검증 질문

승인 기록과 파일 생성 사이에 프로세스가 사라지면, 남은 흔적만 보고 무엇을 말할 수 있는가? 대조 기준은 “대상이 있거나 해시가 같으면 이번 작업이 성공했다”는 규칙이다. 같은 내용의 다른 파일을 두거나, 두 이름 중 하나를 바꾸면 이 규칙만으로는 출처를 구별하지 못한다. 아래 시험은 **구현의 안전 조건**을 확인한다. 다른 제품보다 낫다는 비교 실험이 아니다.

- 기각 조건: 동의 한 번으로 반영 두 건, 기존 대상 교체, 증거 부족 시 성공 판정, 복구 과정의 파일 재생성 중 한 건이라도 관찰
- 대안: 파일을 먼저 쓰고 나중에 기록하는 방식은 기록되지 않은 효과를 남김. 디렉터리와 데이터베이스가 하나의 트랜잭션이라는 가정은 채택하지 않음
- 선택: [SQLite 쓰기 트랜잭션](https://sqlite.org/lang_transaction.html)에 실행 의도와 동의 소모를 함께 기록. 별도 [하드 링크 생성](https://pubs.opengroup.org/onlinepubs/9799919799/functions/link.html)으로 기존 이름을 보존하고 재관측. 실행 중단과 전원 장애를 구분

### 재현 환경

| 항목 | 관찰값 |
| --- | --- |
| 네이티브 | macOS 27.2.1 arm64, Rust 1.100.1 (20ddd0171), Cargo 1.100.1 (3acc79c0c) |
| Linux | Colima arm64, Docker 공식 Rust 1.100.1 slim-bookworm 이미지의 고정 매니페스트, 네트워크 차단·호스트 마운트 없음·일반 사용자·임시 파일 시스템 |
| 도구 무결성 | [Rust 배포 목록](https://static.rust-lang.org/dist/2026-11-27/channel-rust-1.100.1.toml) SHA-256 `5b7037aed7436905b9c8ebc5af92554df9e045408a294a8f08f216ff7687d273`. [공식 키](https://static.rust-lang.org/rust-key.gpg.ascii) 지문 `108F66205EAEB0AAA8DD5E1C85AB96E6FA1BE5FE`, [분리 서명](https://static.rust-lang.org/dist/2026-11-27/channel-rust-1.100.1.toml.asc) 확인 후 rustc·std·cargo·rustfmt·clippy 아카이브 5개 해시 대조 |
| 잠금 파일 | `Cargo.lock` SHA-256 `d4ea6c8d8c01b13df136f682fe93c3968feb875750620f9c870490f5bb7f51ae` |
| 저장소 | rusqlite 0.44.0, libsqlite3-sys 0.41.0 번들 SQLite 3.55.0. [DELETE·EXTRA 동기화](https://sqlite.org/pragma.html#pragma_synchronous), fullfsync, 외래 키, trusted_schema 비활성 설정을 연결마다 재확인 |

링크 확인일 2026-12-17 KST. 아카이브와 체크섬 일치는 알려진 취약점 부재, 종속성 감사, 배포 서명 검증을 대신하지 않는다.

## 명령과 종료 코드

저장소 루트 기준. [첫 사용](../README.md#첫-사용)의 로컬 Rust·캐시 환경을 적용한다. 실제 Mac 빌드에서는 `HOME`·`XDG_CACHE_HOME`·`CLANG_MODULE_CACHE_PATH`도 저장소 아래로 제한했다. Docker 명령에는 원래 사용자의 로컬 Colima 컨텍스트만 사용했다. 경로만 정한 아래 설정은 셸 초기화 파일을 변경하지 않는다.

```sh
export CARGO_TARGET_DIR="$PWD/target" CARGO_PROFILE_DEV_DEBUG=1
export CARGO_HOME="$PWD/.local/cargo" TMPDIR="$PWD/.local/tmp"
export CLANG_MODULE_CACHE_PATH="$PWD/.local/tmp/modcache"
export XDG_CACHE_HOME="$PWD/.local/home/cache"
```

| 명령 | 종료 | 결과 |
| --- | ---: | --- |
| `gpgv --keyring "$PWD/.local/dist/rust-key.gpg" .local/dist/channel-rust-1.100.1.toml.asc .local/dist/channel-rust-1.100.1.toml` | 0 | 프로젝트 전용 배포 목록의 서명 일치 |
| `cargo fetch --target aarch64-apple-darwin` | 0 | 최초 의존성 결정과 잠금 파일 생성 |
| `cargo fmt --all -- --check` | 0 | 서식 일치 |
| `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | 0 | 모든 워크스페이스 대상의 경고 검사 통과 |
| `cargo build --workspace --locked --offline` | 0 | 로컬 개발 빌드 |
| `cargo test --workspace --locked --offline -- --nocapture` | 0 | 코어 7개, 런타임 13개, CLI 5개 통과 |
| `cargo test --workspace --locked --offline --quiet` | 각 0 | 같은 25개 시험 5회 반복, 실패 0건 |
| `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --locked --offline` | 0 | 세 패키지 문서 생성 |
| `cargo fetch --locked --target aarch64-unknown-linux-gnu` | 0 | Linux용 추가 의존성 캐시 준비 |
| `bash -n scripts/check-linux.sh` 및 `shellcheck scripts/check-linux.sh` | 각 0 | 스크립트 구문·정적 검사 |
| `bash scripts/check-linux.sh` | 0 | Linux arm64 오프라인 개발 빌드·동일한 25개 시험 통과 |
| `docker --context colima ps -a --filter label=hearth.core=arm64 --format '{{.Names}} {{.Status}}'` | 0 | 남은 대상 컨테이너 없음 |

[Linux 검증 스크립트](../scripts/check-linux.sh)는 Python 3.11 이상과 이미 내려받은 [고정 이미지](../probes/linux/README.md)가 필요하다. Cargo 입력 파일 16개와 잠금 파일의 SHA-256에 일치하는 패키지 아카이브 57개, 관련 공개 레지스트리 인덱스를 표준 입력으로 전달했다. 캐시 전체, 호스트 디렉터리, 사용자 자격증명은 전달하지 않는다. 컨테이너 내부 실행 명령은 `cargo build --workspace --locked --offline`과 `cargo test --workspace --locked --offline -- --nocapture`다. 180초·2 CPU·메모리 1,536 MiB는 격리 시험의 제한값이지 성능 목표가 아니다.

수동 CLI 표본은 별도 임시 보관함에서 실행한 `printf '손으로 검사한 자료\n' | target/debug/hearth propose "$STORE" review.txt --ttl 900`이며 이후 명령은 README의 사용 순서를 따랐다. 자동 시험의 표본과 다르다.

### 장애 주입 결과

[런타임 시험](../crates/runtime/src/tests.rs)은 테스트 전용 하위 프로세스가 정확한 지점에 도달했다는 신호를 보낸 뒤 종료 신호 9를 보낸다. 프로세스가 살아 있는 동안 두 번째 소유자 잠금은 실패해야 한다. 종료 뒤 기록이 `intent`인지 확인하고 `recover`로 관측한다. 환경 변수로 이 경로를 여는 코드는 제품 바이너리에 포함되지 않는다.

| 강제 종료 지점 | 이후 조작 | 복구 기록 |
| --- | --- | --- |
| 실행 의도 커밋 직후 | 없음 | `unknown` |
| 준비 파일 동기화 직후 | 없음 | `unknown` |
| 준비 파일 동기화 직후 | 같은 내용이지만 다른 inode인 대상 생성 | `unknown` |
| 새 이름 연결 직후 | 없음 | `observed_match` |
| 새 이름 연결 직후 | 내용 변경 | `refuted` |
| 새 이름 연결 직후 | 대상 이름 이동 | `unknown` |

여섯 조건 모두 복구 전후의 대상 파일 유무와 내용이 같았다. 같은 동의로 다시 실행하려는 시도와 두 번째 복구 요청은 거절했다. 실행 의도 트랜잭션의 마지막 명령을 실패시키면 승인 상태로 되돌아가고 파일은 생기지 않았다. 파일 연결 뒤 결과 기록만 실패시키면 의도가 남았고, 재실행 대신 관측만 했다.

### CLI와 SDK 판정

| 입력·조작 | 관찰한 결과 |
| --- | --- |
| 수동 CLI 표본(한글 27바이트) 제안·승인·반영·현재 검사·영수증 대조 | 각 0, 링크 2개가 같은 inode를 가리키고 권한 `0600` |
| `apply` 8개 프로세스 동시 요청 | 0 한 건, 3 일곱 건. 실행 의도 1개와 결과 1개 |
| 재초기화 / 범위 밖 이름·Bidi·과대 입력 / 다른 승인 해시 | 각각 1 / 2 / 3 |
| `propose`·`approve`·`apply` 직전 출력 파이프 수신자 종료 | 각 5, `list`·`show`에서 제안·승인·반영 이력 확인. 반영 재시도는 3 |
| 반영 뒤 같은 길이의 다른 바이트로 교체 | `verify` 4, 과거 상태 `verified`와 현재 판정 `refuted` 분리. 기존 영수증은 불변 |
| SQLite 쓰기 잠금으로 승인 만료 경계 통과 | 잠금 획득 뒤 시각 대조, `expired` 기록, 준비 파일과 대상 모두 없음 |
| 전체 1,024건 뒤 제안 | 새 제안은 거절하고 기존 목록과 영수증은 조회 가능 |
| 승인·이벤트 변경, 정상 이력의 뒷부분 제거 | 변경 트리거 또는 복구한 이력과 마지막 해시 불일치로 중단 |

기준 해시 계산은 [제안](../crates/core/src/policy.rs)과 [이벤트](../crates/core/src/receipt.rs)를 구별한다. 각각 `HEARTH:proposal:1` 또는 `HEARTH:entry:1`, NUL 1바이트, 고정된 Rust 타입의 압축 JSON을 이어 SHA-256을 계산한다. 이벤트 입력은 `[seq, at, previous, fact]` 순서다. 제안 필드 순서는 선언 순서이며 임의 JSON 키 정렬이나 자바스크립트 부동소수점 변환을 허용한 범용 규격이 아니다. [고정 벡터](../crates/core/tests/contract.rs)로 호환성을 검사한다.

### 수정 후 재검증

- 구현 중 `cargo check -p hearth-runtime --offline --locked`에서 데이터베이스 정수의 `usize` 변환이 거절됐다(101). 행 수는 `u32`, 이벤트 순번은 `u8`로 읽도록 고친 뒤 같은 검사 통과(0)
- `cargo test -p hearth-runtime --locked --offline -- --nocapture` 최초 병렬 실행 중 보관함 이동 거부 시험의 **오류 종류**가 기대와 달라 1건 실패(101). 단독과 직후 전체 재실행에서 통과해 정확한 원인은 미확정. 새 프로세스 생성과 잠금 해제 직후 오류 종류 검사만 서로 겹치지 않게 시험을 조정한 뒤 전체 시험 5회 추가 통과. 실제 8프로세스 경합은 직렬화하지 않음
- 독립 검토에서 닫힌 출력 파이프를 저장 실패(1)로 잘못 안내하는 문제 확인. 출력 유실(5)과 재조회 명령을 추가한 뒤 제안·승인·반영 세 경우 재검증
- 최초 `cargo build --workspace --release --locked --offline`은 종료 0이었지만 프로젝트 전용 도구의 `rust-objcopy`가 `libLLVM.dylib`를 못 찾아 디버그 정보 제거 중 SIGABRT 경고 발생. 시스템 경로를 변경하지 않고 아래 명령으로 다시 빌드. 최종 릴리스 빌드에서 경고 0건, 시험 25건 통과

```sh
# 이 저장소 아래에만 풀어 둔 macOS 도구 기준. 각 명령 종료 0.
(
  export DYLD_FALLBACK_LIBRARY_PATH="$PWD/.local/toolchain/lib"
  export RUSTFLAGS="-Dwarnings"
  .local/toolchain/lib/rustlib/aarch64-apple-darwin/bin/rust-objcopy --version
  cargo build --workspace --release --locked --offline
  cargo test --workspace --release --locked --offline -- --nocapture
  target/release/hearth --version
)
```

### 로컬 증거

아래 경로는 이번 작업본의 로컬 산출물이다. 사용자 경로와 빌드 캐시가 있는 원본 로그는 Git에 넣지 않았다. 경로·도구·링커 차이 때문에 다른 환경에서도 동일한 바이너리 해시가 나온다고 가정하지 않는다.

| 경로 | SHA-256 |
| --- | --- |
| `.local/proof/native.log` | `5c97572da5a149345c2411d611a6a287c5c122f655c66d51c1d58d423987050c` |
| `.local/proof/release.log` | `b5d7bfd81d96cb026ea040eef4702f30a30fe71b242d8884b3fdcae686757e7f` |
| `.local/proof/linux.log` | `474854b7d91d8745f25e4485b8bdcfff430e70828c29c8777302681383666719` |
| `target/debug/hearth` | `c268b228143eea7960571ca403a0defd947ec2886b82e6fa80c06de180be4014` |
| `target/release/hearth` | `2adcc94052c1d626e4c95ac69075122a5789014e1255f883c93665dafc2bdc60` |

### 한계

이 실험은 신뢰하는 디렉터리에서의 프로세스 중단 시험이다. 커널 장애, 디스크 전원 차단, 같은 계정의 임의 변경, 악의적인 스키마 교체, 하드웨어 동기화 보장은 검증하지 않았다. 장기 보관·이전·복원, 시각적 사칭 전체, 서명된 원격 동의, 실제 사용자 시간·오류율, 부하·퍼징·Loom, Windows 및 다른 아키텍처도 미실행이다. Linux의 임시 파일 시스템 결과는 물리 장치의 내구성 증거가 아니다.
