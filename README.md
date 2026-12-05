# claude-sticky-notify

**확인할 때까지 화면에 떠 있는 Claude Code 알림**

![작업이 종료됐습니다](docs/screenshot.png)
![질문에 응답해주세요](docs/screenshot-ask.png)

Claude Code가 작업을 마치거나 답을 기다리면 화면 위쪽에 배너를 띄웁니다.
몇 초 뒤 사라지는 OS 알림과 달리, 직접 닫기 전까지 그대로 남아 있습니다.

| | OS 알림 | claude-sticky-notify |
|---|---|---|
| 표시 시간 | 몇 초 뒤 사라짐 | **확인할 때까지** |
| 자리를 비웠다 돌아오면 | 놓침 | **바로 보임** |
| 포커스 | 뺏을 수 있음 | 뺏지 않음 |

배너는 클릭하거나 Claude Code에 다시 입력하면 닫힙니다.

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

## 참고

- 상주 프로그램이 아닙니다. 배너가 떠 있는 동안만 실행되며, Windows에서 메모리 약 100KB를 씁니다.
- 클릭으로만 닫히게 하려면 `~/.claude/bin/claude-sticky-notify install --no-auto-dismiss`를 실행하세요.
- macOS와 Linux는 현재 OS 기본 대화상자·알림으로 대신 표시합니다.
- 특정 버전을 설치하려면 설치 명령 전에 환경 변수 `CLAUDE_STICKY_NOTIFY_VERSION`에 태그(예: `v0.1.0`)를 지정하세요.

## 개발

```sh
cargo build --release
cargo test
cargo run --release -- install   # 지금 빌드한 버전으로 설치
```

## 라이선스

MIT · Anthropic과 관련 없는 비공식 커뮤니티 도구입니다.
