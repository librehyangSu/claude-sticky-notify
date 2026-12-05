# claude-sticky-notify

[English](README.md) | **한국어**

**확인할 때까지 화면에 떠 있는 Claude Code 알림**

![작업이 종료됐습니다](docs/screenshot-ko.png)
![질문에 응답해주세요](docs/screenshot-ask-ko.png)

Claude Code가 작업을 마치거나 답을 기다리면 화면 위쪽에 배너를 띄웁니다.
몇 초 뒤 사라지는 OS 알림과 달리, 직접 닫기 전까지 그대로 남아 있습니다.

| | OS 알림 | claude-sticky-notify |
|---|---|---|
| 표시 시간 | 몇 초 뒤 사라짐 | **확인할 때까지** |
| 자리를 비웠다 돌아오면 | 놓침 | **바로 보임** |
| 포커스 | 뺏을 수 있음 | 뺏지 않음 |

Claude Code 세션마다 한 줄씩 쌓이므로, 여러 프로젝트가 차례로 끝나도 놓치지 않습니다.
줄을 클릭하면 그 세션의 터미널이나 편집기 창이 앞으로 오면서 줄이 닫히고,
그 세션에 다시 입력해도 닫힙니다. 우클릭하면 모두 닫힙니다.

## 설치

**Windows**

```powershell
irm https://raw.githubusercontent.com/librehyangSu/claude-sticky-notify/main/install.ps1 | iex
```

**macOS / Linux**

```sh
curl -fsSL https://raw.githubusercontent.com/librehyangSu/claude-sticky-notify/main/install.sh | sh
```

**Rust (cargo)**

```sh
cargo install --git https://github.com/librehyangSu/claude-sticky-notify
claude-sticky-notify install
```

`~/.claude/settings.json`에 훅이 자동으로 등록되고, 새 Claude Code 세션부터 적용됩니다.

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
~/.claude/bin/claude-sticky-notify config                   # 현재 설정 보기
~/.claude/bin/claude-sticky-notify config reset             # 기본값으로
```

- `language`: 배너 언어. `auto`는 OS 표시 언어(macOS·Linux는 `LANG` 등)를 따릅니다.
- 설정은 `~/.claude/claude-sticky-notify.json`에 저장되며, 바로 다음 배너부터 적용됩니다.

## 참고

- 상주 프로그램이 아닙니다. 배너가 떠 있는 동안만 실행되며, Windows에서 메모리 약 100KB를 씁니다.
- 클릭으로만 닫히게 하려면 `~/.claude/bin/claude-sticky-notify install --no-auto-dismiss`를 실행하세요.
- 줄을 클릭하면 그 세션이 실행 중인 창(터미널이나 편집기)을 앞으로 가져옵니다. 특정 탭까지 고르지는 않습니다. Claude 데스크톱 앱의 세션이면 앱이 앞으로 옵니다. Linux에서는 Wayland 네이티브 앱의 창은 이 방식으로 가져올 수 없습니다.
- 모든 OS에서 배너를 직접 그립니다. Linux는 X11 창으로 그리며(Wayland 데스크톱은 XWayland 사용), X 서버가 없으면 데스크톱 알림으로 대신 표시합니다. Linux 배너는 아직 가상 X 서버에서만 테스트했고, 실제 GNOME·KDE 데스크톱에서는 테스트하지 않았습니다.
- 특정 버전을 설치하려면 설치 명령 전에 환경 변수 `CLAUDE_STICKY_NOTIFY_VERSION`에 태그(예: `v0.1.0`)를 지정하세요.

## 개발

```sh
cargo build --release
cargo test
cargo run --release -- install   # 지금 빌드한 버전으로 설치
```

## 라이선스

MIT · Anthropic과 관련 없는 비공식 커뮤니티 도구입니다.
