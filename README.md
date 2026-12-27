# <img src="assets/icon-256.png" width="36" alt=""> AI 사용량 위젯

내 PC에서 쓰는 AI 코딩 에이전트의 **남은 사용량**과 **지금까지 쓴 토큰**을 바탕화면에 보여주는 작은 프로그램입니다. Rust로 만들었습니다.

<img src="docs/screenshot.png" width="328" alt="자세히 보기, 다크 테마(예시 데이터)"> <img src="docs/light.png" width="328" alt="자세히 보기, 라이트 테마(예시 데이터)">

<img src="docs/connect.png" width="328" alt="연결할 AI 고르기(예시 데이터)">

<img src="docs/donut.png" width="224" alt="도넛으로 작게 보기(예시 데이터)"> <img src="docs/mini.png" width="138" alt="아주 작게 보기(예시 데이터)">

*예시 데이터로 찍은 화면입니다.*

## 설치 (Windows)

1. [최신 릴리즈](https://github.com/Yeondaeno/AI_AGENT_WIGETS/releases/latest)에서 `ai-usage-widget-windows.zip`을 내려받습니다.
2. 원하는 폴더에 압축을 풉니다. 두 exe 파일은 같은 폴더에 두세요.
3. `ai-usage-widget.exe`를 실행합니다.

서명되지 않은 프로그램이라 Windows가 "PC 보호" 창을 띄울 수 있습니다. **추가 정보 → 실행**을 누르면 됩니다.

직접 빌드하려면 [Rust](https://rustup.rs)를 설치하고 이 폴더에서 실행하세요. 결과물은 `target/release`에 생깁니다.

```bash
cargo build --release
```

## 사용법

- 빈 곳이나 카드를 끌면 창이 움직입니다. 위치는 기억됩니다.
- 카드를 누르면 입력·출력·캐시·모델별 사용량이 펼쳐집니다.
- 숫자에 마우스를 올리면 정확한 토큰 수가 나옵니다.
- 위쪽 버튼: 새로고침, 항상 위에 표시, 아주 작게 보기, 도넛으로 작게 보기, 설정, 최소화, 닫기
- **항상 위에 표시**(핀)를 켜면 작업 표시줄을 누르거나 바탕 화면 보기(`Win+D`)를 해도 계속 보입니다. 끄면 엑셀 같은 다른 프로그램을 쓸 때는 그 창 뒤로 가려지고, 브라우저나 AI 앱(Claude, ChatGPT 등), 바탕 화면을 볼 때는 위에 보입니다.
- 작업 표시줄에 겹치게 놓으면 바로 위로 올라옵니다.
- **작게 보기**에서는 남은 사용량이 도넛 그래프로 나옵니다. 도넛에 마우스를 올리면 초기화 시각이 보이고, 카드를 누르면 자세히 보기로 돌아갑니다.
- **아주 작게 보기**에서는 AI마다 로고, 링, 퍼센트만 나옵니다. 5시간과 주간 한도 중 **더 적게 남은 쪽**을 보여줍니다. 끌면 옮겨지고, 누르면 원래 크기로 돌아옵니다. 트레이 아이콘을 오른쪽 클릭해 **크게 보기**를 눌러도 됩니다.
- **닫기**를 눌러도 끝나지 않고 작업 표시줄 오른쪽 트레이에 남습니다. 트레이 아이콘을 누르거나 위젯을 다시 실행하면 창이 나타납니다. 아이콘이 안 보이면 `^`를 눌러 보세요. 완전히 끝내려면 트레이 아이콘을 오른쪽 클릭해 **종료**를 누릅니다.
- **AI 연결하기**를 누르면 연결할 수 있는 AI 목록이 나옵니다. 켠 AI만 기록을 읽고 화면에 보여줍니다. 처음 실행하면 이 PC에서 쓰고 있는 AI가 자동으로 연결됩니다. 연결을 끊어도 그때까지의 토큰 기록은 남습니다. 끊은 동안 쓴 만큼은 다시 연결할 때 읽지만, 그사이 원본이 지워졌다면 빠집니다.
- 설정의 **화면 테마**에서 자동, 라이트, 다크 중 하나를 고릅니다. 자동은 Windows의 앱 모드를 따라갑니다.
- 키보드로도 쓸 수 있습니다. `Tab`으로 옮기고 `Space`로 누르며, `Esc`는 설정과 연결 목록을 닫습니다. 투명도는 좌우 화살표로 조절합니다.
- 설정의 **유리 투명도**로 바탕화면이 비치는 정도를 조절합니다. Windows 설정에서 `애니메이션 효과`를 끄면 위젯의 움직임도 꺼집니다.

## 무엇을 볼 수 있나

| 에이전트 | 누적 토큰 | 남은 사용량 |
| - | - | - |
| Claude (Claude Code CLI·데스크톱 앱의 Code 탭·IDE, Cowork) | O | O (구독 계정, 채팅·클라우드 포함) |
| ChatGPT (Codex CLI, 데스크톱 앱, IDE) | O | O (구독 계정) |
| Gemini CLI, OpenCode | O | X |
| Grok (Grok Build CLI) | O (사용량 파일이 생긴 버전부터) | X |
| Hermes Agent | O | X |
| GitHub Copilot CLI | O | X |
| Qwen Code, Kimi Code, Kilo Code | O | X |
| Cline (CLI), Pi, OpenClaw | O | X |
| Cursor | X | X |

남은 사용량의 X는 지금은 위젯이 확인할 수 없다는 뜻입니다. **Cursor**는 토큰도 PC에 제대로 남기지 않아 연결할 수 없고, 목록에서 [Cursor 사용량 페이지](https://cursor.com/dashboard?tab=usage)로 가는 버튼만 있습니다.

Hermes Agent는 대화별 합계만 남깁니다. 그래서 위젯을 설치하기 전의 대화는 마지막으로 쓴 날에 한꺼번에 더해집니다.

claude.ai나 ChatGPT의 **일반 채팅**은 토큰 수가 PC에 저장되지 않아 셀 수 없습니다.

### 위젯을 설치하기 전의 사용량

에이전트가 PC에 남긴 기록을 읽으므로 설치 전 사용량도 나옵니다. 다만 이미 지워진 기록은 되살릴 수 없습니다.

- **Claude Code**는 30일이 지난 기록을 지웁니다. 지워진 만큼은 Claude Code의 통계 파일(`stats-cache.json`)로 계산해 `삭제된 로그 (추정)`으로 표시합니다.
- **Gemini CLI**도 기본 설정에서 30일이 지나면 지웁니다. 지워진 만큼은 알 수 없습니다.
- **ChatGPT(Codex)**는 2025년 9월 이전 버전의 기록에 토큰 수가 없습니다.

위젯이 한 번 읽은 기록은 따로 보관하므로, 설치한 뒤에는 원본이 지워져도 누적량이 줄지 않습니다.

### 토큰을 세는 기준

합계 = 입력 + 출력(추론 포함) + 캐시 저장 + 캐시 재사용. 보통 캐시 재사용이 대부분을 차지하며, 이를 뺀 합계는 카드를 펼치면 보입니다. 대화를 이어하거나 분기해서 복사된 기록은 한 번만 셉니다.

Claude Code는 긴 대화를 요약할 때처럼 대화 기록에 나오지 않는 요청도 보냅니다. Claude Code가 따로 적어 두는 합계와 비교해 빠진 만큼을 더하고, 카드를 펼치면 `대화 요약 등 부가 요청`으로 보여줍니다.

### Claude 전체 사용량

`Claude 전체 사용량`은 채팅, 클라우드 세션, Claude Code, Cowork를 모두 합친 양입니다. Claude는 이들의 사용량을 [하나의 한도로 묶어 셉니다](https://support.claude.com/en/articles/11647753-how-do-usage-and-length-limits-work). 위젯은 주간 한도의 사용률을 기록해 두고, 늘어난 만큼을 오늘과 최근 7일로 나눠 더합니다. 다른 기기에서 쓴 양도 들어갑니다.

- 단위는 토큰이 아니라 **주간 한도를 100%로 본 비율**입니다. 채팅과 클라우드 세션은 토큰 수를 PC에 남기지 않습니다.
- `오늘`에 `약`이 붙으면 추정치입니다. 주간 한도는 1% 단위로만 알 수 있어, 같은 양에도 더 크게 움직이는 5시간 한도로 더 잘게 계산합니다. 두 한도의 비율을 알아낼 만큼 쓴 뒤부터 나옵니다.
- 위젯을 처음 켠 날의 `오늘`은 처음 확인한 시각부터 셉니다. 비율을 알아내면 그때의 5시간 구간이 시작된 시각까지 거슬러 셉니다.
- 초기화 혜택처럼 예정보다 일찍 한도가 비워져도 이어서 셉니다.
- 위젯이 꺼져 있던 동안 늘어난 양은 그 시간에 고르게 쓴 것으로 봅니다.
- 토큰 수는 `이 PC에 기록된 토큰`에 따로 나옵니다.

### 남은 사용량을 확인하는 방법

- **Claude**: 5분마다 PC에 있는 Claude Code에 `/usage`를 물어봅니다. 토큰을 쓰지 않는 명령입니다. 데스크톱 앱에 들어 있는 Claude Code도 사용하므로 따로 설치하지 않아도 되지만, 앱 로그인과는 별개라 **처음 한 번 로그인**해야 합니다. 카드에 `Claude Code 로그인` 버튼이 보이면 누르고 브라우저에서 마치세요. 설정에서 **상태줄 연동**을 켜면 터미널에서 쓰는 동안 바로 갱신됩니다.
- **ChatGPT**: Codex가 응답을 받을 때마다 기록하는 값을 읽습니다. 그래서 마지막으로 Codex를 쓴 시점의 값이며, 카드에 `n분 전 기준`으로 표시됩니다.

## 개인정보

- 위젯은 인터넷에 접속하지 않습니다. `/usage` 확인은 설치된 Claude Code가 직접 합니다.
- 로그인 토큰이나 API 키를 읽지 않습니다. 로그인 여부는 인증 파일이 있는지만 보거나 Claude Code에 물어서 확인합니다.
- 대화 내용은 저장하지 않습니다. 시각, 모델 이름, 토큰 수만 보관합니다.

## 설정 파일

`%LOCALAPPDATA%\ai-usage-widget\config.json` (설정을 한 번 바꾸면 만들어집니다. 고친 뒤 위젯을 다시 실행하세요.)

| 항목 | 기본값 | 뜻 |
| - | - | - |
| `query_claude_usage` | `true` | Claude 남은 사용량 자동 확인 |
| `claude_query_minutes` | `5` | 확인 간격(분) |
| `scan_seconds` | `30` | 기록을 다시 읽는 간격(초) |
| `compact` | `false` | 도넛으로 작게 보기 |
| `mini` | `false` | 아주 작게 보기 |
| `theme` | `"system"` | 화면 테마. `"system"`(Windows 설정), `"light"`, `"dark"` |
| `transparency` | `0.12` | 유리가 비치는 정도(0~0.45) |
| `connected` | 자동 | 연결한 AI. `claude`(Cowork 포함), `codex`(ChatGPT), `gemini`, `opencode`, `grok`, `hermes`, `copilot`, `qwen`, `kimi`, `kilo`, `cline`, `pi`, `openclaw` |
| `extra_homes` | `[]` | 추가로 읽을 홈 폴더. WSL 예: `["\\\\wsl$\\Ubuntu\\home\\me"]` |

## 터미널에서 보기

`ai-usage-cli.exe`로 같은 정보를 볼 수 있습니다. `report --json`은 엑셀 등 다른 프로그램으로 가져갈 때 쓰면 편합니다.

```bash
ai-usage-cli report --json
```

## 코드 구조

| 파일 | 역할 |
| - | - |
| `src/sources/` | 에이전트별 기록 읽기 |
| `src/store.rs` | 읽은 기록을 보관하는 장부(SQLite) |
| `src/claude_limits.rs`, `src/statusline.rs` | Claude 남은 사용량 |
| `src/account.rs` | Claude 전체 사용량 계산 |
| `src/ui.rs`, `src/icons.rs` | 위젯 화면과 아이콘 |
| `assets/` | 아이콘, 로고, 글꼴. 글꼴은 [Pretendard](https://github.com/orioncactus/pretendard)를 줄인 것으로 OFL 1.1을 따릅니다 |
| `src/glass.rs`, `src/glass.wgsl`, `src/motion.rs` | 리퀴드 글래스 효과와 애니메이션 |
| `src/theme.rs` | 라이트와 다크 테마의 색 |
| `src/place.rs` | 작업 표시줄을 피하고 다른 창과 앞뒤 순서를 정하는 부분 |
| `src/worker.rs`, `src/tray.rs`, `src/platform.rs` | 백그라운드 작업, 트레이, 운영체제별 처리 |
| `src/bin/ai-usage-cli.rs` | 터미널용 프로그램 |
| `tests/scan.rs` | 가짜 기록으로 계산이 맞는지 확인하는 테스트 |

## 상표

Claude, ChatGPT, Gemini, Grok 등 화면에 나오는 AI의 이름과 로고는 각 회사의 상표이며 AI를 구분하는 용도로만 썼습니다. 이 프로그램은 각 회사가 만들거나 보증한 것이 아닙니다.
