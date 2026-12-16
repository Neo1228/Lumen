# HEARTH

**검토한 메모와 실제 보관한 메모가 같은지, 작업이 끊긴 뒤에도 확인할 수 있을까?** 이 저장소는 그 질문을 시험하는 단일 사용자용 Rust SDK와 CLI다. 원본을 수정하지 않고, 소유자가 승인한 텍스트 한 건을 전용 보관함에 새로 만든다. 같은 이름이 있으면 내용이 같아도 덮어쓰지 않는다.

실행기, 대화형 에이전트, 원격 승인 서비스가 아니다. 텍스트에 명령문이 들어 있어도 데이터로만 다룬다. [검증 기록](docs/validation.md)과 [Linux 제한 실험](probes/linux/README.md)은 별개다. 후자는 SDK의 실행 권한을 넓히지 않는다.

## 첫 사용

대상은 macOS 또는 Linux의 신뢰할 수 있는 로컬 파일 시스템이다. Rust 1.100.1과 C 빌드 도구가 필요하다. 이 작업본의 로컬 도구가 있으면 현재 셸에서만 사용한다. 새 체크아웃에서는 해당 행을 건너뛰고 이미 검증한 도구를 사용한다.

```sh
umask 077
mkdir -p .local/tmp .local/cargo
if test -x "$PWD/.local/toolchain/bin/rustc"; then
    export PATH="$PWD/.local/toolchain/bin:$PATH"
fi
export CARGO_HOME="$PWD/.local/cargo" TMPDIR="$PWD/.local/tmp"
# 새 환경에서만 캐시 준비: cargo fetch --locked --target "$(rustc -vV | awk '/^host:/ {print $2}')"
cargo build --workspace --locked --offline
H="$PWD/target/debug/hearth"
CASE_DIR=$(mktemp -d "$PWD/.local/example.XXXXXX")
STORE="$CASE_DIR/store"
"$H" init "$STORE"
printf '회의 후 확인할 항목: 배포 일정\n' | "$H" propose "$STORE" follow-up.txt --ttl 900
```

출력 JSON에서 `destination`, `proposal`(소유자·동작·정책·검증 조건·만료 시각·바이트 수·해시), `content`를 직접 확인한다. 제안의 `run_id`와 `proposal_digest`를 아래 입력에 사용한다. 다른 화면에서 받은 해시나 제안자가 주장한 검사 결과를 대신 쓰지 않는다.

```sh
printf 'run_id: '; read -r ID
"$H" show "$STORE" "$ID"
printf '검토한 proposal_digest: '; read -r DIGEST
"$H" approve "$STORE" "$ID" "$DIGEST"
```

거절하거나 승인 후 마음이 바뀌면 `apply` 전에 `"$H" reject "$STORE" "$ID" "$DIGEST"`를 실행한다. 계속 진행할 때만 다음을 실행한다.

```sh
"$H" apply "$STORE" "$ID"
"$H" verify "$STORE" "$ID"
"$H" export "$STORE" "$ID" > "$CASE_DIR/receipt.json"
printf '별도로 보관한 최종 tip: '; read -r TIP
"$H" check "$TIP" < "$CASE_DIR/receipt.json"
```

`verify`는 `verified` 또는 `observed_match`로 끝난 작업만 현재 파일과 다시 대조한다. `unknown`·`refuted`는 새 파일을 관측하지 않고 기록한 사유를 표시한다. `check`는 이전에 별도로 보관한 마지막 이벤트 해시와 영수증의 이력을 대조한다. **영수증이 유효해도 현재 파일이 다를 수 있다.** 영수증 자체에서 방금 복사한 `tip`은 독립된 기준이 아니다. `export`에는 원문이 없지만 파일명, OS 사용자 UID, 시각, 해시 등 식별 가능한 정보가 남는다. 검토 화면과 출력 파일을 외부에 공유하지 않는다.

## 응답 유실과 복구

1. **ID 유실:** `"$H" list "$STORE"`로 최신 제안부터 ID, 기록 상태, 생성·만료 시각만 조회. 비슷한 시각에 여러 건이 있으면 `show`로 대상과 원문을 대조
2. **상태 확인:** `"$H" show "$STORE" "$ID"`로 기록 확인. `valid_at_read`는 조회 순간의 값이며 실제 실행 직전에 다시 검사
3. **실행 중단:** `intent`인 경우에만 `"$H" recover "$STORE" "$ID"`로 관측. 파일 재생성과 자동 재시도 금지
4. **수동 판단:** `unknown`·`observed_match`·`refuted`는 성공 아님. 원본과 증거를 보존하고 결과를 따로 확인. 미확정 상태를 감추기 위한 재제안 금지

| 기록 상태 | 의미와 후속 조치 |
| --- | --- |
| `proposed` / `approved` | 제안 보관 / 한 번의 실행 동의. 아직 실행하지 않은 상태 |
| `rejected` / `expired` | 거절·철회 / 실행 전 유효 기간 종료. 해당 동의의 재사용 불가 |
| `intent` | 동의 소모와 실행 의도 기록 완료. 실행 여부는 미확정 |
| `verified` | 실행 당시 일치 확인. 현재 상태는 `verify`의 `verdict`로 별도 판단 |
| `observed_match` | 중단 후 대상과 보관용 링크가 검토 내용과 일치. 당시 생성 주체는 미확정 |
| `conflict` | 반영 시점에 같은 이름 존재. 기존 파일 보존 |
| `refuted` / `unknown` | 바이트·메타데이터 불일치 / 판단 근거 부족 |

명령이 종료 코드 0을 반환해도 의미는 명령마다 다르다. `reject`는 거절 기록, `check`는 기록의 일관성, `verify`는 실제 일치 확인을 뜻한다. `verify`의 `state`는 과거 기록이고 `verdict`는 확보한 근거에 따른 판정이다.

| 종료 코드 | 판정 |
| ---: | --- |
| 0 | 요청한 동작의 성공. `apply`와 `verify`는 `verified`일 때만 0 |
| 1 | 보관함 생성·저장소·입출력·내부 오류. 초기화 중 중단된 경로는 보존하고 새 경로 사용 |
| 2 | 잘못된 인수·입력·정책·영수증·해시 기준 |
| 3 | 권한·상태·승인 대상 불일치, 경합, 만료, 이름 충돌, 한도 초과 등 |
| 4 | 반증·미확정·복구 후 일치 관측 또는 커밋 결과 확인 필요 |
| 5 | 결과 JSON 전송 실패. 저장은 끝났을 수 있으므로 `list`와 `show`부터 확인 |

## SDK와 저장 경계

- [hearth-core](crates/core/src/lib.rs): 승인에 묶을 제안과 관측값, 유한 상태 전이, 버전별 해시, 외부 기준을 이용한 `Receipt::check`. 파일이나 데이터베이스 없이 사용 가능
- [hearth-runtime](crates/runtime/src/lib.rs) → `hearth-core`: `Store::init/open`, `propose/show/list`, `approve/reject`, `apply/recover/verify/export`. SDK 호출자가 신뢰 주체이며 `Ok(Receipt)`만으로 반영 성공을 판정하지 않음
- [hearth-cli](crates/cli/src/main.rs) → 두 라이브러리: 소유자용 JSON 명령. 원문 입력은 크기 제한을 둔 표준 입력만 허용
- 모든 패키지는 `publish = false`. SDK 0.1의 외부 호환성, 배포 이름, 라이선스는 미확정. 저장 형식 v1과 API 버전은 별도 관리. 미지원 저장 형식 자동 이전 금지

```mermaid
sequenceDiagram
  actor Owner as 소유자
  participant H as Store
  participant DB as SQLite
  participant FS as 전용 디렉터리
  Owner->>H: 원문과 대상 이름 제안
  H->>DB: 원문 스냅숏과 제안 기록
  H-->>Owner: 원문·대상·효과·제안 해시 표시
  Owner->>H: 제안 해시 승인
  H->>DB: approved
  Owner->>H: apply
  H->>DB: BEGIN IMMEDIATE, 동의·시각 대조, intent, COMMIT
  alt 정상 흐름
    H->>FS: witness 신규 작성, 동기화, 재검사
    H->>FS: 파일 연결 직전 만료 여부 재확인, linkat으로 stage 신규 생성
    H->>FS: 디렉터리 동기화, 두 이름·바이트 대조
    H->>DB: verified 또는 실패 판정
  else intent 이후 종료로 결과 미기록
    Owner->>H: recover
    H->>FS: 다시 만들지 않고 관측
    H->>DB: observed_match / refuted / unknown
  end
```

### 설계상 한도

- 소유자가 직접 지정하는 새 보관함 한 곳. 소유자 전용 디렉터리 `0700`, 일반 파일 `0600`, 동일 파일 시스템의 하드 링크 필요. 다른 프로세스와 공유하는 잠금은 `Store` 생존 기간에만 유지
- 대상 이름 `[a-z0-9][a-z0-9_-]{0,47}\.txt` 하나. 경로 구분자와 임의 확장자 금지
- UTF-8 1~65,536바이트. Rust `trim` 후 빈 문자열, CR(LF와 조합한 CRLF 포함), ESC 등 제어 문자와 [지정한 방향 제어 문자](crates/core/src/policy.rs) 거부. LF와 탭은 JSON 이스케이프로 표시. 시각적으로 비슷한 글자와 모든 비가시 문자의 탐지, 내용의 진위 판별은 범위 밖
- 제안 시점부터 1~3,600초, 기본 900초. Unix 초 기준 만료 시각은 포함하지 않음. 실행 의도 기록 시점과 파일 연결 직전에 검사. 시계가 마지막 이벤트보다 뒤로 가면 중단하나 시간 조작 방어 또는 시스템 호출 완료 시각 보장은 아님
- 보관함당 1,024건, 건별 최대 4개 이벤트. 자동 삭제·압축 없음. 거절한 원문, 실패한 작업의 준비 파일도 남을 수 있음. 보관 수명 관리와 암호화가 필요한 민감 자료 입력 금지

### 보장하지 않는 것

**같은 계정으로 저장소를 쓸 수 있는 비신뢰 코드에는 안전하지 않다.** 검토와 실행은 신뢰하는 소유자만 한다. 제안 해시는 인증 수단이 아니다. 스키마, 체크섬, 변경 방지 트리거와 잠금은 운영체제 관리자의 위조를 방지하지 않는다. 신뢰할 수 없는 상위 디렉터리, ACL로 다른 사용자가 쓰기 가능한 경로, 원격·동기화 폴더를 사용하지 않는다.

`stage/파일명`과 `witness/실행ID`는 같은 파일의 두 이름이다. 하나를 수정하면 둘이 함께 바뀌므로 백업이 아니다. 검토 당시 내용과의 비교에는 별도 데이터베이스의 스냅숏과 해시를 사용한다. 경로·장치·inode가 바뀌면 기존 승인을 그대로 승계하지 않는다. 복원 도구, 전원 차단·저장장치 장애 보장, 서비스 배포, 모델·ACP·MCP 연결, 임의 코드 실행은 구현 범위 밖이다.
