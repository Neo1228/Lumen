# Linux에서 확인한 두 가지 제한

2026-12-17 KST · Colima Linux 6.8.0-117-generic aarch64 · Docker Engine 29.5.2 · GCC 12.2.0

**결론.** 허용한 디렉터리의 파일은 계속 읽고 쓸 수 있었고, 다른 디렉터리에 있는 합성 파일은 새로 열 수 없었다. 별도 자식 프로세스에서는 평소 허용되던 호출 하나만 추가로 차단했다. **이 결과로 임의 프로그램 실행을 허용하지 않는다.** HEARTH의 텍스트 보관 경로가 이 장치를 이용하는 것도 아니다.

## 재현 조건과 명령

이 실험은 Linux arm64 전용이다. Rust 코어나 SDK에 운영체제별 FFI나 의존성을 추가하지 않고 커널 헤더와 C 컴파일러로 시스템 호출 자체만 대조했다. 프로젝트와 별도로 검증할 수 있는 고정 입력 시험이다. 컴파일러가 들어 있는 [Docker 공식 Rust 이미지](https://hub.docker.com/_/rust) 중 아래 태그에서 확인한 Linux arm64 매니페스트를 고정했다. 해시는 같은 이미지인지 대조하는 값이지 서명자나 빌드 경로를 보증하지 않는다.

실행 위치는 저장소 루트다. 기본 Colima 인스턴스의 로컬 Unix 소켓이 필요하다. 이미지가 없을 때만 아래 pull 명령에 네트워크를 사용한다. 실험 스크립트는 내려받기를 허용하지 않는다.

```sh
docker --context colima manifest inspect docker.io/library/rust:1.100.1-slim-bookworm
docker --context colima pull --platform linux/arm64 docker.io/library/rust@sha256:84f97561042dd55e7468b69947699e96dd6bbc2471f7b7912f0623a3a7baf5b8
sh -n probes/linux/run.sh
shellcheck probes/linux/run.sh
probes/linux/run.sh
docker --context colima ps -a --filter label=hearth.probe=fixed-arm64 --format '{{.Names}} {{.Status}}'
```

위 명령은 각각 종료 코드 **0**이었다. 마지막 조회에서 일치하는 컨테이너는 없었다. 이미지 캐시는 남는다. 별도 입력 거부 시험인 `probes/linux/run.sh unexpected`는 컨테이너 기동 전 종료 코드 **64**로 끝났다.

- 실행 파일: `run.sh` SHA-256 `c76697186c0e3091d273ad19854a951bf7c72235173d38c338fd662c1144b651`
- 고정 입력: `probe.c` SHA-256 `0ae7090254764209ad5d9a115feef76f846f701d52c885f083d6d4a72fad51ce`
- 컨테이너 내부 컴파일: `/usr/bin/cc -std=c11 -Wall -Wextra -Werror -O2 -x c - -o ./fixed`
- 컨테이너 내부 실행: `/usr/bin/timeout 30s ./fixed`. 30초는 무한 대기를 막는 시험 제한으로, 제품 성능 기준이 아님

## 실제 표준 출력

```text
Linux 6.8.0-117-generic aarch64
cc=12.2.0
landlock before permit=rw deny=rw
landlock abi=4 rights=READ_FILE,WRITE_FILE
landlock after permit=rw deny.read_open=EACCES deny.write_open=EACCES
seccomp before getpid=ok getppid=ok
seccomp after getpid=ok getppid=EPERM
parent landlock=0 seccomp=0 fixture_mismatch=0
```

## 판정 방법

1. 호스트 디렉터리를 마운트하지 않고 `probe.c`만 표준 입력으로 넣는다. 읽기 전용 컨테이너에서 일반 사용자로 실행한다. 빌드와 합성 파일 쓰기에는 매번 새로 만든 임시 파일 시스템만 쓴다. 기본 seccomp 필터와 권한 상승 금지를 유지한다.
2. 첫 자식이 두 파일에 동일한 읽기·쓰기 권한이 있는지 먼저 확인한다. 기존 파일 핸들을 모두 닫고 [Landlock](https://docs.kernel.org/userspace-api/landlock.html)에서 `READ_FILE`과 `WRITE_FILE` 두 권한만 다룬다. 허용한 디렉터리의 파일은 다시 열어 한 바이트를 변경하고 확인한다. 다른 파일을 읽기용과 쓰기용으로 새로 열 때 모두 **EACCES**여야 한다. 부모가 변경한 값과 그대로여야 하는 값을 독립적으로 대조한다.
3. 둘째 자식은 먼저 두 호출이 모두 허용되는지 확인한다. 기존 필터 위에 [seccomp](https://docs.kernel.org/userspace-api/seccomp_filter.html) 규칙을 하나 더 적용한 뒤 `getpid`는 그대로 성공하고 `getppid`는 **EPERM**이어야 한다. 이 규칙은 커널 필터가 실제로 설치되는지를 확인하는 대조군일 뿐 제품용 허용 목록이 아니다.
4. 두 시험과 부모 대조가 모두 일치할 때만 0이다. 결과 불일치·비정상 종료는 실패다. 커널 기능 미지원 또는 외부 정책상 설치 불가 등은 77로 분리하며 통과로 세지 않는다. 스크립트, Docker, 컴파일러, 시간 제한의 오류도 모두 실패로 취급한다. 미지원 환경 자체는 재현하지 않았다.

## 남은 위험

- Landlock ABI 4는 이 게스트에서 조회한 값이다. 다른 커널, 이미 열린 FD, 파일 생성·삭제·이름 변경·잘라내기, 다른 파일 시스템이나 링크의 안전성을 뜻하지 않는다.
- [네트워크 없음](https://docs.docker.com/engine/network/drivers/none/)은 Docker 바깥 경계에서 설정했다. 루프백은 남는다. 외부 요청, 목적지 제한, 자격증명 브로커는 구현하거나 시험하지 않았다.
- COW, pidfd, 전체 자식 회수, VM 자체의 격리, macOS 네이티브 통제는 미검증이다. 이 두 시험은 서로 다른 자식에서 실행하므로 둘을 조합한 프로필의 동작도 입증하지 않는다.
- 실험 제한값은 자원 사용을 제한하기 위한 선택이다. 지연·부하·침해 대응 능력에 관한 측정 결과가 아니다.

외부 링크 열람일: 2026-12-17 KST.
