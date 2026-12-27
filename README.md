# Undummy

Windows 11에서 낭비되는 저장 공간을 정리하고, 파일을 설명으로 찾고, 느려진 이유를 쉬운 말로 알려주는 데스크톱 앱입니다.

## 기능

- **용량 정리**: 캐시, 임시 파일, 중복 파일, 오래된 설치 파일 등을 찾아 휴지통으로 옮깁니다.
- **파일 찾기**: "작년 여름에 받은 계약서 PDF"처럼 찾습니다. 허락하면 문서 내용과 사진 속 글자도 읽습니다.
- **상태 진단**: 프로세서, 메모리, 디스크, 그래픽 사용량과 느려진 원인을 확인된 원인과 추정으로 나눠 표시합니다.
- **컴퓨터 사양**: 부품과 Windows 정보를 보고 복사합니다.
- **정리 기록**: 옮긴 파일을 원래 자리로 복원합니다.

## 삭제 규칙

- 목록, 경로, 총용량을 보여 준 뒤 두 번 확인해야 옮깁니다.
- 영구 삭제하지 않고 휴지통으로 보냅니다. 휴지통을 비워야 실제 공간이 늘어납니다. "휴지통 비우기"는 따로 확인을 받습니다.
- 시스템 폴더, 설치된 프로그램, 레지스트리는 건드리지 않습니다.
- 문서, 사진, 영상은 자동으로 선택하지 않습니다. 중복 파일은 원본 하나를 반드시 남깁니다.
- 확인한 뒤에 바뀐 파일과 사용 중인 파일은 건너뜁니다.

모든 작업은 이 컴퓨터 안에서만 합니다. 외부로 보내는 정보는 없습니다.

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
cargo test -p undummy-core -p undummy-clean -p undummy-find
cd app
npx @tauri-apps/cli@2 build
```

화면만 예시 데이터로 보려면 `npm --prefix ui run dev`를 실행하고 http://localhost:5173 을 엽니다.

| 폴더 | 내용 |
| --- | --- |
| `core` | 읽기 전용 스캔, 사양, 상태 진단 (Rust) |
| `clean` | 휴지통으로 보내기, 기록, 복원 |
| `find` | 파일 색인과 검색 |
| `app` | 데스크톱 앱 (Tauri 2) |
| `ui` | 화면 (TypeScript) |
| `docs` | 설계 |

글꼴: Pretendard (SIL Open Font License 1.1)
