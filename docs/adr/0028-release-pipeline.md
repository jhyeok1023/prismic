# 0028. 릴리스는 Fedora 컨테이너의 GitHub Actions로 만들고 포터블 압축 파일로 배포한다

- 상태: 채택
- 날짜: 2026-12-06

## 배경

1.0.0 준비 단계에서 배포용 CI가 필요하다. 코드는 `Skins/`, config.toml, records.db를 모두 실행 파일 옆에서 찾으므로(`prismic-config`) 설치 프로그램 없이 압축을 풀어 쓰는 형태가 맞다.

## 결정

- 검사(fmt, clippy, test)는 `ci.yml`이 PR과 main 푸시에서 한다. Windows 교차 clippy도 같이 돈다. `release.yml`은 빌드와 패키징만 한다. 태그는 검사를 통과한 main 커밋에 찍는다.
- 모든 잡은 `ubuntu-latest` 위의 `fedora:45` 컨테이너에서 돈다. 개발 환경과 ADR 0022의 교차 빌드 설정(dnf의 `SDL3-devel`, `mingw64-SDL3`, RPM Fusion `ffmpeg-devel`)을 그대로 재현하고 `scripts/build-windows.sh`를 수정 없이 쓰기 위해서다. 대신 Linux 바이너리가 Fedora glibc에 묶여 더 오래된 배포판에서 안 돌 수 있다.
- Windows도 Linux에서 교차 빌드한다. FFmpeg는 BtbN FFmpeg-Builds의 LGPL v3 공유 빌드를 릴리스 태그로 고정해 받는다. `latest`는 빌드마다 DLL이 바뀌어 LGPL 소스 제공 대상을 특정할 수 없기 때문이다. 버전을 올릴 때는 `.github/actions/setup/action.yml`의 URL과 `THIRD-PARTY-NOTICES.md`의 FFmpeg 항목(태그, 커밋, 소스 링크)을 함께 고친다. 압축 파일에는 LGPL 전문(`FFMPEG-LICENSE.txt`)을 넣는다. BtbN이 오래된 릴리스를 지우면 URL이 깨질 수 있다.
- 모든 크레이트가 `[workspace.package]`의 버전과 라이선스(BSD-3-Clause) 하나를 쓴다. 릴리스 때는 이 한 줄만 올린다. 태그 `vX.Y.Z`와 다르면 `scripts/check-tag-version.sh`가 릴리스를 막는다.
- 압축 파일은 `prismic`, `prismic-launcher`, 빈 `Skins/`, LICENSE, 서드파티 고지, README와 Windows용 DLL로 구성한다. 빈 폴더는 git에 담을 수 없어 `scripts/package-release.sh`가 만든다.
- 서드파티 고지는 Rust 의존성은 `cargo-about`(`about.toml`, `about.hbs`)로, SDL3·FFmpeg는 `THIRD-PARTY-NOTICES.md`에 수동으로 쓴다. 허용 라이선스는 `about.toml`이 정한다. MPL-2.0(symphonia)과 WTFPL(ffmpeg-next)도 허용한다.
- GitHub Release는 `--draft`로 만들고 공개는 사람이 한다. 코드 서명은 하지 않는다.

## 결과

- 태그 푸시 한 번으로 Linux tar.gz와 Windows zip이 draft Release에 올라간다.
- 의존성을 추가해 새 라이선스가 나오면 `cargo about`가 실패하므로 `about.toml`을 고쳐야 한다.
- Windows 압축 파일은 실제 Windows에서 소리, 입력, 지연을 아직 검증하지 못했다(0022).
- Windows SmartScreen 경고가 뜰 수 있다.
