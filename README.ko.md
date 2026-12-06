# claude-sticky-notify

[![Release](https://img.shields.io/github/v/release/librehyangSu/claude-sticky-notify)](https://github.com/librehyangSu/claude-sticky-notify/releases/latest) [![CI](https://img.shields.io/github/actions/workflow/status/librehyangSu/claude-sticky-notify/ci.yml?branch=main&label=CI)](https://github.com/librehyangSu/claude-sticky-notify/actions/workflows/ci.yml) [![Rust](https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2FlibrehyangSu%2Fclaude-sticky-notify%2Fmain%2FCargo.toml&query=%24.package%5B%27rust-version%27%5D&label=rust&suffix=%2B&color=orange&logo=rust)](Cargo.toml) [![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey)](#설치) [![License](https://img.shields.io/github/license/librehyangSu/claude-sticky-notify)](LICENSE)

[English](README.md) | **한국어**

**확인할 때까지 화면에 떠 있는 Claude Code 알림**

![Claude Code 작업 완료 알림 배너: "작업이 종료됐습니다", 기본 clay 테마](docs/screenshot-ko.png)
![Claude Code 응답 대기 알림 배너: "질문에 응답해주세요", dark 테마](docs/screenshot-ask-ko.png)

Claude Code가 작업을 마치거나 답을 기다리면(권한 요청, 질문) 화면 위쪽에 항상 위에 뜨는 배너를 띄웁니다.
몇 초 뒤 사라지는 OS 알림과 달리, 직접 닫기 전까지 그대로 남아 있습니다.
Windows, macOS, Linux에서 의존성 없는 작은 실행 파일 하나로 동작합니다.

| | OS 알림 | claude-sticky-notify |
|---|---|---|
| 표시 시간 | 몇 초 뒤 사라짐 | **확인할 때까지** |
| 자리를 비웠다 돌아오면 | 놓침 | **바로 보임** |
| 포커스 | 뺏을 수 있음 | 뺏지 않음 |

Claude Code 세션마다 프로젝트 이름과 세션 제목이 붙은 줄이 하나씩 쌓이므로, 여러 세션이 차례로 끝나도 놓치지 않습니다.
각 줄은 클릭하거나 그 세션에 다시 입력하면 닫히고, 우클릭하면 모두 닫힙니다.
배너는 끌어서 옮길 수 있고, 다음 배너도 옮겨 둔 자리에 뜹니다.

## 동작 방식

[Claude Code 훅(hooks)](https://code.claude.com/docs/en/hooks)으로 동작합니다.

| Claude Code 이벤트 | 배너 |
|---|---|
| `Stop` (작업 완료) | 그 세션에 **작업이 종료됐습니다** 줄 |
| `Notification` (권한 요청, 입력 대기, elicitation 대화상자), `AskUserQuestion`의 `PreToolUse` | **질문에 응답해주세요** 줄 |
| `UserPromptSubmit`, `AskUserQuestion`의 `PostToolUse` | 그 세션의 줄이 닫힘 |

## 설치

**Windows**

```powershell
irm https://raw.githubusercontent.com/librehyangSu/claude-sticky-notify/main/install.ps1 | iex
```

**macOS / Linux**

```sh
curl -fsSL https://raw.githubusercontent.com/librehyangSu/claude-sticky-notify/main/install.sh | sh
```

**Rust (cargo)** (Rust 1.88 이상)

```sh
cargo install --git https://github.com/librehyangSu/claude-sticky-notify
claude-sticky-notify install
```

`~/.claude/settings.json`에 훅이 자동으로 등록되고, 열려 있는 세션에도 바로 적용됩니다.

**업데이트**

같은 설치 명령을 다시 실행하세요. 최신 릴리스로 바이너리를 바꾸고 설정은 그대로 둡니다.
`--no-auto-dismiss`로 설치했다면 다시 붙여 주세요. cargo로 설치했다면 `cargo install`에 `--force`를 붙입니다.

**제거**

```powershell
& "$env:USERPROFILE\.claude\bin\claude-sticky-notify.exe" uninstall | Out-Host
```

```sh
~/.claude/bin/claude-sticky-notify uninstall
```

## 설정

```sh
~/.claude/bin/claude-sticky-notify config set language ko   # auto(기본) | en | ko
~/.claude/bin/claude-sticky-notify config set theme auto     # clay(기본) | auto | light | dark
~/.claude/bin/claude-sticky-notify config set rows 1         # 1 ~ 5(기본 3)
~/.claude/bin/claude-sticky-notify config set opacity 0.8   # 0.3 ~ 1(기본, 불투명)
~/.claude/bin/claude-sticky-notify config reset position    # 다시 화면 위 가운데로
~/.claude/bin/claude-sticky-notify config                   # 현재 설정 보기
~/.claude/bin/claude-sticky-notify config reset             # 기본값으로
```

- `language`: 배너 언어. `auto`는 OS 표시 언어(macOS·Linux는 `LANG` 등)를 따릅니다.
- `theme`: 배너 색. `clay`는 Claude의 색이고, `light`·`dark`는 ✻ 표시만 clay인 무채색입니다. `auto`는 OS의 라이트/다크 모드를 따릅니다(Linux는 GNOME의 `color-scheme` 또는 `GTK_THEME`). `light`·`dark`는 글자 대비가 WCAG AA 기준(4.5:1 이상)을 지킵니다.
- `rows`: 줄로 보여 줄 세션 수. 나머지는 "+N" 줄에 개수로 표시됩니다.
- `opacity`: 배너 불투명도. Linux에서는 컴포지팅 창 관리자가 있어야 하며, 없으면 불투명하게 그려집니다.
- `position`: 배너가 뜨는 자리. 배너를 끌어서 옮기면 저장되고, `auto`는 마우스 포인터가 있는 화면의 위 가운데입니다.
- 설정은 `~/.claude/claude-sticky-notify.json`에 저장되며, 바로 다음 배너부터 적용됩니다.

## 참고

- 상주 프로그램이 아닙니다. 배너가 떠 있는 동안만 실행되며, Windows에서 메모리 약 100KB를 씁니다.
- 전체화면 게임: 배너는 테두리 없는 창이나 창 모드 전체화면에서만 게임 위에 뜹니다. 독점 전체화면 게임 위에는 어떤 창도 그릴 수 없어서, 배너는 게임을 벗어날 때까지 그 아래에서 기다립니다. 게임 중에도 보려면 게임을 테두리 없는 창 모드로 설정하세요.
- 클릭으로만 닫히게 하려면 `~/.claude/bin/claude-sticky-notify install --no-auto-dismiss`를 실행하세요.
- 모든 OS에서 배너를 직접 그립니다. Linux는 X11 창으로 그리며(Wayland 데스크톱은 XWayland 사용), X 서버가 없으면 데스크톱 알림으로 대신 표시합니다. Linux 배너는 아직 가상 X 서버에서만 테스트했고, 실제 GNOME·KDE 데스크톱에서는 테스트하지 않았습니다.
- 특정 버전을 설치하려면 설치 명령 전에 환경 변수 `CLAUDE_STICKY_NOTIFY_VERSION`에 태그(예: `v0.1.0`)를 지정하세요.

## 자주 묻는 질문

### Claude Code 작업이 끝나면 알림을 받으려면?

위의 설치 명령 하나만 실행하세요. `~/.claude/settings.json`에 훅이 등록되고,
이후 모든 Claude Code 세션이 작업을 마치거나 답을 기다릴 때 배너를 띄웁니다.

### Claude Code 세션 여러 개를 동시에 써도 되나요?

됩니다. 세션마다 프로젝트 이름과 세션 제목이 붙은 줄이 따로 생기므로, 서로 덮어쓰지 않습니다.

### 포커스를 뺏거나 백그라운드에서 계속 실행되나요?

아니요. 배너는 키보드 포커스를 가져가지 않고, 배너가 떠 있는 동안만 실행됩니다.

### 전체화면 게임 위에도 뜨나요?

테두리 없는 창이나 창 모드 전체화면 게임 위에는 뜹니다. 독점 전체화면 게임(Alt+Tab 때 화면이 깜빡이는 경우)은 위에 창이 올라오면
전체화면이 풀리므로, Windows에서는 배너가 게임 아래에서 기다렸다가 게임을 벗어나면 다시 위로 올라옵니다.

## 개발

```sh
cargo build --release
cargo test
cargo run --release -- install   # 지금 빌드한 버전으로 설치
```

## 라이선스

MIT · Anthropic과 관련 없는 비공식 커뮤니티 도구입니다.
