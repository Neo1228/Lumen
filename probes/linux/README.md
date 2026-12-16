# Linux 격리 실험: 취소한 작업과 허용한 작업의 차이

**쓰기 직전에 취소하면 복사본이 그대로 남을까?** 같은 조건에서 취소와 쓰기를 한 쌍으로 묶어 10회 반복했다. 취소한 10건은 원본과 복사본 모두 `a`였다. 쓰기를 허용한 10건은 복사본만 `A`로 바뀌었다. 부모는 직접 만든 자식 20개의 종료 상태를 확인하고 모두 회수했다.

이 실험은 HEARTH의 [메모 보관 경로](../../README.md)와 별개로 고정한 한 바이트만 다룬다. **임의 명령 실행을 허용하지 않으며 일반 작업자까지 격리했다고 보지 않는다.**

## 가설과 판정 기준

기존 실험(`4b4b9fe`)은 서로 다른 자식에서 파일 접근과 시스템 호출을 따로 제한했다. 두 제한을 함께 걸어도 허용한 작업이 끝나는지, 쓰기 직전에 취소한 자식이 실제로 멈췄는지는 확인하지 않았다.

두 제한을 함께 건 자식이 쓰기 허가를 기다릴 때 부모가 전용 파이프를 닫으면 복사본을 바꾸지 않고 종료한다고 가정했다. 취소만 시험하면 원래 쓰기가 불가능한 경우도 성공처럼 보인다. 같은 코드로 쓰기까지 마친 경우를 대조군으로 둔 이유다.

| 시점 | 확인 항목 | 실패 기준 |
| --- | --- | --- |
| 준비 | 같은 임시 파일 시스템에 일반 파일 2개, 서로 다른 inode, 링크 수 각각 1 | 파일 공유, 소유자 불일치, 크기나 SHA-256 불일치 |
| 제한 전 | 두 파일 모두 읽기와 쓰기용 열기 성공, `getpid`·`getppid` 성공 | 사전 접근 실패를 차단 성공으로 오인 |
| 제한 후 | 복사본 열기 성공, 원본 읽기용과 쓰기용 열기 모두 `EACCES`, `getpid` 성공, `getppid`만 `EPERM` | 예상 밖 허용·거부 또는 다른 오류 |
| 취소 | 자식의 준비 신호 직후 파이프 닫기, 자식 종료 코드 42, 원본과 복사본 모두 `a` | 취소 뒤 내용 변경, 다른 종료 상태 |
| 쓰기 | 새 자식의 준비 신호 직후 쓰기 허가, 자식 종료 코드 0, 원본 `a`·복사본 `A` | 원본 변경, 복사본 불일치 |
| 회수 | 두 경우 모두 직접 생성한 자식의 종료 관측·회수, 파일 재검사 | 종료 미확인, 다른 자식 회수, 최종 해시 불일치 |

### 대조 절차

[실행 스크립트](run.sh)는 [일반 복사](https://man7.org/linux/man-pages/man1/cp.1.html)(`cp --reflink=never`)를 쓴다. 파일 한 개의 내용 변화를 구분하는 데 별도 마운트나 COW가 필요하지 않다. 생성 직후와 두 시험이 끝난 뒤 [sha256sum](https://man7.org/linux/man-pages/man1/sha256sum.1.html)으로 두 파일을 각각 대조한다. 두 시험 사이에는 부모가 파일을 새로 열어 한 바이트를 직접 읽는다.

[실험 코드](probe.c)는 자식마다 [Landlock](https://docs.kernel.org/userspace-api/landlock.html)의 `READ_FILE`·`WRITE_FILE`을 먼저 제한한다. 이어 기존 필터에 [seccomp](https://docs.kernel.org/userspace-api/seccomp_filter.html) 규칙 하나를 추가한다. 원본 파일과 복사본의 기존 핸들은 물려주지 않는다. 두 제한이 모두 작동한 뒤에만 자식이 준비 신호를 보낸다.

부모는 직접 만든 자식의 ID로만 [pidfd_open](https://man7.org/linux/man-pages/man2/pidfd_open.2.html)을 호출한다. [waitid](https://man7.org/linux/man-pages/man2/waitid.2.html)의 `P_PIDFD` 지원을 먼저 확인하고 시험을 시작한다. 취소는 자식이 전용 [파이프의 EOF](https://man7.org/linux/man-pages/man7/pipe.7.html)를 읽고 스스로 종료하는 방식이다. 부모는 종료 통지를 받은 뒤 자식 ID와 종료 사유를 대조한다. 이미 회수한 자식이 다시 대기 대상이 되지 않는지도 확인한다.

## 재현 환경과 명령

2026-12-17 05:42:22~05:42:27 KST에 시험했다. 외부 문서 열람일은 2026-12-17 KST다.

- 호스트: macOS arm64
- 게스트: Colima Linux 6.8.0-117-generic aarch64
- 도구: Docker Engine 29.5.2, GCC 12.2.0

저장소 루트에서 실행한다. 기본 Colima Unix 소켓과 캐시한 [Docker 공식 Rust 이미지](https://hub.docker.com/_/rust)가 필요하다.

고정 이미지: `docker.io/library/rust@sha256:84f97561042dd55e7468b69947699e96dd6bbc2471f7b7912f0623a3a7baf5b8`

이미지가 없으면 자동으로 내려받지 않는다. 다이제스트만으로 공급자 신원이나 빌드 경로를 증명할 수는 없다.

[Docker CLI 설정](https://docs.docker.com/reference/cli/docker/)은 계정의 기본 컨텍스트 대신 고정한 로컬 소켓과 비어 있는 설정 디렉터리를 사용한다. 셸 환경을 지우고 호출해 사용자 설정의 [프록시 환경 변수](https://docs.docker.com/engine/cli/proxy/)를 전달하지 않는다.

소스 크기는 65,536바이트로 제한한다. 호스트와 게스트는 컴파일 전에 소스의 SHA-256을 각각 확인한다. 호스트 마운트 없이 표준 입력으로만 소스를 보낸다.

[컨테이너](https://docs.docker.com/reference/cli/docker/container/run/)는 읽기 전용 루트와 전용 tmpfs 64 MiB를 사용한다. UID·GID 65534로 실행하며 모든 capability를 제거한다. 권한 상승을 금지하고 기본 seccomp 필터를 유지한다.

프로세스 64개, 메모리 512 MiB, CPU 1개가 상한이다. [네트워크 없음](https://docs.docker.com/engine/network/drivers/none/)에도 루프백은 남는다.

준비와 종료 대기는 각각 3초로 제한한다. [컨테이너 내부 기한](https://man7.org/linux/man-pages/man1/timeout.1.html)은 컴파일·대조 포함 30초, 종료 유예는 2초다. 호스트의 데몬 연결 시간은 여기에 포함하지 않는다.

```sh
set -eu
mkdir -p .local/proof
sh -n probes/linux/run.sh
shellcheck probes/linux/run.sh
python3 -B probes/linux/test_runner.py -v
for i in 01 02 03 04 05 06 07 08 09 10; do
  file=".local/proof/boundary-$i.log"
  probes/linux/run.sh > "$file" 2>&1
  cmp .local/proof/boundary-01.log "$file"
done
shasum -a 256 .local/proof/boundary-*.log
/usr/bin/env -i HOME=/var/empty PATH=/usr/bin:/bin "$(command -v docker)" \
  --config /var/empty --host "unix://$HOME/.colima/default/docker.sock" \
  ps -a --filter label=hearth.probe=fixed-arm64 --format '{{.Names}} {{.Status}}'
```

위 명령의 종료 코드는 모두 0이었고 마지막 조회에서 해당 컨테이너는 없었다. 로그 10개의 내용은 바이트 단위로 같았다.

회차마다 별도 컨테이너를 썼지만 커널과 이미지가 같고 취소를 항상 먼저 시험했다. 이 표본으로 성능이나 다른 환경의 성공률을 추정하지 않는다.

| 항목 | SHA-256 |
| --- | --- |
| `probes/linux/run.sh` | `fa5d6a19af614a990fa1c734a6d37d32a44f3755ff01b7f4c0f4672239325f8b` |
| `probes/linux/probe.c` | `67929d054b9d14a4de78de438e735f2d2e9c5b9b507f6e413cf3d3e996f70a69` |
| `probes/linux/test_runner.py` | `328b4698200a1cac7d747a9c3dc28810f0bd83063aa56e0991b2370dc5f74608` |
| 회차별 표준 출력·오류 합본 | `83025825c17d1adba39b05ceedd1e464f397f0cd28efd0dc1aea0cbbdba3a0a6` |

### 실제 출력 한 회분

```text
Linux 6.8.0-117-generic aarch64
cc=12.2.0
ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb  original/item
ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb  permit/item
before stage=rw_open original=rw_open getpid=ok getppid=ok
landlock abi=4 rights=READ_FILE,WRITE_FILE
combined stage=rw_open original.read=EACCES original.write=EACCES getpid=ok getppid=EPERM
pidfd mode=cancel_eof ready=yes reaped=yes exit=42 original=a stage=a
before stage=rw_open original=rw_open getpid=ok getppid=ok
landlock abi=4 rights=READ_FILE,WRITE_FILE
combined stage=rw_open original.read=EACCES original.write=EACCES getpid=ok getppid=EPERM
pidfd mode=write ready=yes reaped=yes exit=0 original=a stage=A
ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb  original/item
559aead08264d5795d3909718cdd05abd49572e84fe55590eef31a88a08fdffd  permit/item
```

### 기동 거부와 실패 기록

- `probes/linux/run.sh unexpected`: 종료 64, 사용자 인자 거절
- `HOME="$PWD/.local/proof" probes/linux/run.sh`: 종료 77, 로컬 소켓 부재로 기동 거절
- [사전 검사](test_runner.py): 시험 9개 통과, 건너뜀 0개, 모의 Docker 응답 4종에서 `run` 호출 0회
- 초기 실패(각 명령 종료 1): ShellCheck SC2016, 모의 CLI 따옴표 오류로 호출 기록 4건 누락, Python 정적 검사 경고

변수 확장을 게스트에서만 처리하는 이유를 명시하고 내부 스크립트도 분리 검사했다. 모의 CLI의 분기와 호출 기록도 고쳤다.

`shellcheck -s sh .local/proof/inner.sh`, `ruff check --no-cache probes/linux/test_runner.py`, `ruff format --check --no-cache probes/linux/test_runner.py` 각각 종료 코드 0을 확인했다.

고정 소스의 해시 불일치, 크기 초과, 심볼릭 링크는 66으로 거부한다. 환경이나 필수 기능이 맞지 않을 때의 77은 통과가 아니다. 게스트에서 필수 기능을 적용하지 못하면 쓰기 허가를 보내지 않는다. 다른 종료 코드도 성공으로 해석하지 않는다.

모의 CLI 시험은 기동 여부만 검증한다. 커널 기능 자체가 없는 게스트와 실제 기한 초과는 별도 재현하지 않았다.

## 남은 위험

파일 생성과 삭제, 이름 변경, 잘라내기와 열린 파일 핸들 통제는 시험하지 않았다. COW와 전원 장애도 검증 범위 밖이다.

비협조적 작업자나 전체 자식 트리의 강제 종료는 확인하지 않았다. 쓰기를 허가한 뒤 이미 발생한 효과는 이 방식으로 취소하지 못한다.

다음 시험은 취소와 쓰기 허가가 겹친 경우다. 어느 쪽이 먼저 확정됐는지, 종료 기록이 사라졌을 때 실제 결과를 어디까지 다시 대조할 수 있을지 확인해야 한다.
