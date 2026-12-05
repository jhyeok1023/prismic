# 0009. 결과 화면을 LR2 결과 스킨으로 그리고, CLEAR/FAILED 두 벌을 부팅 때 읽어 둔다

- 상태: 채택
- 날짜: 2026-12-05

## 배경

플레이가 끝나면 점수를 콘솔에 출력하고 곧바로 곡 선택으로 돌아갔다(ADR 0008 "플레이 결과 화면은 없다").

요구 사항:
- 결과 화면을 설정한 LR2 결과 스킨(`#INFORMATION` 7)으로 그린다.

LITONE5 `Result/result.lr2skin` 분석:
- 쓰는 커맨드는 이미지·숫자·글자·`#LR2FONT`·`#STARTINPUT`·`#FADEOUT`이다. 곡 선택 조립기와 런타임(`SelectRenderer`)이 이미 처리한다.
- 그 밖에 `#SRC/DST_GAUGECHART_1P`, `#SRC/DST_NOTECHART_1P`, `#SRC/DST_BUTTON`, `#STRETCH`가 있다.
- `#IF,90`(CLEAR)·`#IF,91`(FAILED)로 배경, 판정 문자 연출, `#STARTINPUT`을 로드할 때 고른다.
- 한 번 읽는 데 debug 약 3.3초, release 약 0.25초가 걸리고 이미지는 196 MiB다.

검토한 선택지(로드 때 `#IF`):

| 선택지 | 판단 |
|---|---|
| 부팅 때 한 벌(op 없이) | 두 분기가 모두 빠져 배경과 연출이 없다 |
| 플레이가 끝난 뒤 결과 op로 읽기 | LR2·beatoraja 방식이다. 모든 로드 op가 맞게 평가되고 VRAM을 상주시키지 않는다. 결과 화면이 뜨기 전에 기다린다(release 약 0.25초 + 업로드 약 0.4초, debug 수 초) |
| 부팅 때 CLEAR용·FAILED용 두 벌 | 결과 화면이 바로 뜬다. VRAM이 약 390 MiB 상주한다. 90/91이 아닌 결과 op로 `#IF`하는 스킨은 틀린다 |

## 결정

로드 방식, 그래프 범위, ESC·CLI 동작은 사용자가 정했다.

- 흐름: 곡 선택 → 결정 → 플레이 → 결과 → 곡 선택. CLI 경로는 결과 화면이 끝나면 종료한다.
- `prismic_skin::load_result_skin`
  - 곡 선택 조립기를 그대로 쓰고 `SelectSkin`을 돌려준다.
  - `#IF`는 인자 `SystemOps`로 평가한다. DST 그리기 조건의 커스텀 옵션이 아닌 op는 그릴 때 평가한다.
  - `SystemOps::disabled`(거짓인 줄 아는 op)를 더해, 반대쪽 분기 op가 모르는 op 경고를 남기지 않게 한다.
- 결과 스킨은 부팅 때 CLEAR용(`enabled` 90, `disabled` 91)과 FAILED용(반대)을 별도 스레드에서 읽는다. 텍스처는 결정 화면처럼 나눠 올려 상주시킨다.
- 결정·결과 화면 텍스처 업로드는 플레이 중에는 하지 않는다. 플레이가 시작될 때 아직 다 올리지 못했으면 결과 화면은 업로드가 끝날 때까지 기다린다.
- 게이지 그래프와 노트 분포 그래프는 이번에 구현하지 않는다. 버튼, `#STRETCH`와 함께 unsupported 경고만 남긴다.
- 플레이 중 ESC를 누르면 그때까지의 판정으로 결과 화면을 보여준다. 게이지와 상관없이 FAILED다.
- 오토플레이 결과는 보여주지 않는다.
- 결과 화면 시간 흐름(beatoraja `MusicResult`): `#STARTINPUT` 뒤 Enter 또는 ESC로 페이드아웃 타이머(2)를 켠다. `#FADEOUT`이 지나면 떠난다.
- 스킨 값(`src/result.rs`, 번호는 beatoraja `SkinProperty`):
  - 클리어/실패, DJ LEVEL, 판정별 수와 FAST/SLOW, 점수, 점수율, 콤보, 미스 카운트, 게이지, 곡 정보를 준다.
  - DJ LEVEL은 IIDX 기준이다. EX 점수가 최대 EX 점수(판정 대상 노트 수 × 2)의 k/9 이상이면 그 등급이다(https://iidx.org/compendium/exscore).
  - FAST/SLOW는 beatoraja처럼 offset 0을 FAST로 센다. 합계(423/424)는 PGREAT를 뺀다.
  - 점수 기록 DB가 없으므로 이전 기록과 비교하는 op(갱신, 이전 랭크, 기록 그리기)는 거짓이고 그 숫자는 그리지 않는다.
- 설정에 `[skin.result]`를 더하고 런처에 결과 화면(종류 7)을 더한다.
- 플레이가 아닌 화면의 시스템 폰트(`TextRenderer`)는 `App`이 든다. CLI 경로도 결과 화면을 그리려고 폰트를 찾고, 없으면 결과 화면을 건너뛴다.
- 이 ADR은 ADR 0008의 "플레이 결과 화면은 없다"를 대체한다.

## 결과

- 결과 스킨 두 벌과 결정 스킨이 VRAM에 계속 남는다. LITONE5 기준 결과 스킨만 약 390 MiB다.
- 부팅·곡 선택 동안 올릴 텍스처가 늘어난다. 8 MiB/프레임이면 결과 두 벌에 약 50프레임이 든다.
- 결과 op 중 90/91이 아닌 것(랭크 등)으로 `#IF`하는 스킨은 그 분기가 빠진다. 그런 스킨이 생기면 플레이 뒤 로드로 바꾸는 것을 다시 검토한다.
