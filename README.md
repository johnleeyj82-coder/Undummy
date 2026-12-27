# Undummy

Windows 11에서 낭비되는 저장 공간을 찾고, 무엇인지 쉬운 말로 설명하는 데스크톱 앱입니다.

**현재 버전은 찾기만 합니다. 파일을 지우거나 바꾸는 코드는 없습니다.**

## 지금 되는 것

- 드라이브 스캔: 단계별 진행률, 취소, 중복 비교 건너뛰기
- 정리 가능한 용량: 캐시, 임시 파일, 오래된 로그, 휴지통, 중복 파일, 오래된 설치 파일, `node_modules`, 삭제한 앱의 잔여 파일(추정)
- 따로 표시: 대용량 파일, 1년 넘게 바뀌지 않은 파일, 건드리면 안 되는 파일
- 폴더별 용량 지도
- 컴퓨터 사양 확인과 복사

아직 없는 것: 상태 진단, 설명으로 파일 찾기, 휴지통으로 보내기와 복원.

## 실행

1. [Actions](../../actions)에서 가장 최근에 성공한 "Windows 빌드"를 엽니다. GitHub 로그인이 필요합니다.
2. 아래쪽 `Undummy-Windows`를 내려받아 압축을 풉니다.
3. `bundle` > `nsis` 폴더의 `Undummy_..._x64-setup.exe`를 더블클릭합니다. 관리자 권한은 필요 없습니다.

코드 서명이 없어서 Windows가 "알 수 없는 게시자" 경고를 표시할 수 있습니다.

## 개발

[Rust](https://rustup.rs)와 [Node.js](https://nodejs.org)가 필요합니다.

```
npm --prefix ui install
npm --prefix ui run build
cargo test -p undummy-core
cd app
npx @tauri-apps/cli@2 build
```

화면만 예시 데이터로 보려면 `npm --prefix ui run dev`를 실행하고 http://localhost:5173 을 엽니다.

| 폴더 | 내용 |
| --- | --- |
| `core` | 읽기 전용 스캔과 사양 확인 (Rust) |
| `app` | 데스크톱 앱 (Tauri 2) |
| `ui` | 화면 (TypeScript) |
| `docs` | 설계 |

글꼴: Pretendard (SIL Open Font License 1.1)
