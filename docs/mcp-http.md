# MCP HTTP 와 tailnet

데몬(`wz daemon`)은 stdio MCP(`wz mcp`)와 같은 도구를 Streamable HTTP 로도 연다(#185). 다른
기기의 에이전트가 쓰려면 이 HTTP 를 `tailscale serve` 로 자기 tailnet 에만 내보낸다(#186).
GUI 를 닫아도 데몬이 살아 있는 한 HTTP 도 계속 답한다.

```text
다른 기기의 에이전트 ──HTTPS(tailnet)──▶ tailscale serve ──▶ http://127.0.0.1:52187/mcp (wz 데몬)
```

## 1. 데몬에서 켜기

`daemon.toml`(`wz daemon config` 가 위치를 알려 준다)에 적는다. 기본은 꺼짐이다.

```toml
[mcp_http]
enabled = true
# 루프백만 받는다(127.0.0.1, ::1). 0.0.0.0 같은 주소는 데몬이 시작하지 않는다.
listen = "127.0.0.1:52187"
# 도구가 읽을 수 있는 폴더. 이 밖의 경로(root·path·old·new)는 도구 오류다. 꼭 적는다.
data_roots = ["C:/Nexon/Maple/Data"]
# root 를 생략한 도구 호출이 쓸 폴더. 없으면 data_roots 의 첫째.
# data_root = "C:/Nexon/Maple/Data"
# tailscale serve 가 넘기는 Host 이름(아래 2 의 기계 이름). 루프백 이름은 늘 받는다.
allowed_hosts = ["my-pc.tail1234.ts.net"]
# 토큰 파일. 없으면 실제로 읽은 daemon.toml(WZ_DAEMON_CONFIG 로 고른 파일 포함) 옆의
# mcp-token 이고, 파일이 없으면 데몬이 새로 만든다
# (Unix 는 0600). 토큰을 바꾸려면 파일을 지우고 데몬을 다시 띄운다.
# token_file = "..."
```

설정은 데몬이 시작할 때만 읽는다. 바꾼 뒤에는 데몬 자체를 다시 띄운다: `wz daemon stop` 다음
`wz daemon start`(또는 데몬을 멈춘 뒤 GUI 를 켠다). GUI 만 닫았다 다시 열면 떠 있는 데몬에 다시
붙을 뿐이라 새 설정이 적용되지 않는다. 그리고 확인한다.

```text
$ wz daemon status
데몬 실행 중: pid 4242, 버전 0.2.0
  …
  MCP HTTP: http://127.0.0.1:52187/mcp (토큰 파일 C:\Users\me\AppData\Roaming\wzcr\mcp-token)
    tailnet 에 열기 (docs/mcp-http.md):
    tailscale serve --bg http://127.0.0.1:52187
```

GUI 상태 표시줄에는 "데몬 연결됨 (pid …) · MCP HTTP" 단추가 보인다. 누르면(키보드는 Tab 으로
가서 Enter) "데몬 상태" 창이 열리고, 주소·토큰 파일·`tailscale serve` 명령을 글로 고르거나
"주소 복사"·"tailscale serve 명령 복사" 단추로 복사한다. 데몬이 막 떠서 아직 여는 중이면 "시작 중",
포트가 이미 쓰이면 "MCP HTTP 를 열지 못했다", 데몬에 상태를 묻지 못하면 "MCP HTTP 상태를 확인할 수
없음" 이 보인다(설정으로 끈 "꺼짐" 과 다르다). `wz daemon status` 도 같은 넷(꺼짐·시작 중·주소·열지
못함)을 구분한다.

## 2. tailnet 에만 내보내기

데몬이 도는 기기에서 한 번 실행한다. `--bg` 는 재부팅 뒤에도 유지된다. 먼저 `tailscale serve status`
로 이 기기의 HTTPS 443 `/` 가 이미 다른 데 쓰이는지 본다. `wz daemon status` 가 보여 주는
`tailscale serve --bg http://127.0.0.1:52187` 은 아래 첫 줄을 줄여 쓴 것이다.

```sh
tailscale serve --bg --https=443 --set-path=/ http://127.0.0.1:52187
tailscale serve status    # https://my-pc.tail1234.ts.net/ → http://127.0.0.1:52187
```

* 주소는 `https://<기계 이름>.<tailnet 이름>.ts.net/mcp` 가 된다. 인증서는 tailscale 이 붙인다
  (관리 콘솔에서 HTTPS 인증서를 켜 둬야 한다).
* `tailscale serve` 는 들어온 `Host` 를 그대로 넘긴다. 그래서 `allowed_hosts` 에 그 이름을
  적어야 한다. 적지 않으면 데몬이 4xx 로 거부한다(DNS 리바인딩 방어).
* `listen` 을 IPv6 루프백(`[::1]:52187`)으로 두면 `tailscale serve --bg http://[::1]:52187`
  이 된다. 대상 주소의 IPv6 대괄호를 지키는 수정(tailscale/tailscale#21058)이 들어간 Tailscale 이
  필요하다(v1.102.5 소스에는 없고 v1.104.1 소스에는 있다). 기본 `127.0.0.1` 은 상관없다.
* 인터넷에 여는 `tailscale funnel` 은 쓰지 않는다. 토큰이 있어도 게임 데이터를 바깥에 열 까닭이 없다.
* 끄기: `tailscale serve status` 에서 `/` 가 이 데몬(`http://127.0.0.1:52187`)을 가리키는지 보고
  `tailscale serve --https=443 --set-path=/ off` 로 그 경로만 지운다. `--set-path` 없이
  `--https=443 off` 를 쓰면 443 의 다른 경로도, `tailscale serve reset` 은 다른 serve 설정도 모두
  지운다.
* tailnet 의 다른 기기가 모두 붙을 수 있다. 붙을 기기를 줄이려면 관리 콘솔의 접근 정책(ACL)으로
  데몬 기기의 443 을 그 기기에만 연다.

## 3. 에이전트 설정

토큰은 1 의 토큰 파일 내용이다. 토큰을 저장소·채팅에 붙이지 않는다. 환경 변수로 넘긴다.

Claude Code:

```sh
claude mcp add --transport http wz https://my-pc.tail1234.ts.net/mcp \
  --header "Authorization: Bearer $WZ_MCP_TOKEN"
```

`.mcp.json` 처럼 JSON 으로 적는 클라이언트:

```json
{
  "mcpServers": {
    "wz": {
      "type": "http",
      "url": "https://my-pc.tail1234.ts.net/mcp",
      "headers": { "Authorization": "Bearer ${WZ_MCP_TOKEN}" }
    }
  }
}
```

같은 기기에서는 tailscale 없이 `http://127.0.0.1:52187/mcp` 로 붙어도 된다. 데몬을 쓰지 않는
stdio 도 그대로다(`wz mcp --data-root <폴더>`).

## 4. 무엇을 막는가

| 요청 | 결과 |
| --- | --- |
| `Authorization` 없음·틀림 | 401 |
| `/mcp` 밖 경로 | 404 |
| 모르는 `Host` | 4xx (rmcp 검사) |
| `data_roots` 밖 파일 경로(`..`·심볼릭 링크 포함) | 도구 오류(`isError`) |
| `listen` 이 루프백이 아님 | 데몬이 시작하지 않는다 |

도구는 모두 읽기 전용이고 산출물(PNG·HTML)은 응답에 붙거나 `wz://artifact/…` 리소스로 읽는다
(MCP 정책). 원본이나 호출자가 고른 경로에 쓰는 도구는 없다. 256 KiB 를 넘는 산출물은 데몬이 도는
기기의 산출물 폴더(`daemon.toml` 의 `artifact_dir`, `wz daemon config` 가 위치를 보여 준다)에 파일로
저장되고, 데몬이 지우지 않는다.

## 5. 확인할 것(사용자 기기)

클라우드 CI 는 루프백 HTTP 까지만 시험한다(`crates/wz-cli/tests/mcp_http.rs`). 다른 기기에서
tailnet 으로 붙어 `tools/list` 와 `wz_node_list` 가 되는지는 데몬을 띄운 기기와 다른 기기에서
확인한다. 아래는 게임 데이터가 있는 Windows PC 에서 데몬을 띄우고 Mac 에서 붙는 예다. 두 기기가
같은 tailnet 에 로그인돼 있어야 한다.

### Windows PC(데몬, PowerShell)

1. `wz daemon config` 로 `daemon.toml` 위치를 본다.
2. 이 기기의 tailnet 이름을 본다. 끝의 `.` 은 뺀다.

   ```powershell
   (tailscale status --json | ConvertFrom-Json).Self.DNSName
   ```

3. `daemon.toml` 에 1 절의 `[mcp_http]` 를 적는다. `data_roots` 는 게임 데이터 폴더, `allowed_hosts`
   는 2 의 이름이다.
4. `wz daemon stop`, `wz daemon start` 다음 `wz daemon status` 에
   `MCP HTTP: http://127.0.0.1:52187/mcp` 가 보이는지 본다.
5. 관리 콘솔에서 HTTPS 인증서를 켜고 2 처럼 `tailscale serve status` 로 `/` 가 비었는지 본 뒤
   `tailscale serve --bg --https=443 --set-path=/ http://127.0.0.1:52187`,
   `tailscale serve status` 를 실행한다.
6. 토큰 파일(4 의 `wz daemon status` 가 알려 준다. 기본 이름은 `mcp-token`, `token_file` 로 바꿀 수
   있다)을 Taildrop 으로 Mac 에 보낸다. Taildrop 은 관리 콘솔에서 Send Files 가 켜져 있고, 두 기기가
   같은 사용자의 태그 없는 기기일 때만 오간다. 같은 tailnet 에 있는 것만으로는 안 된다.

   ```powershell
   tailscale file cp <토큰 파일> <mac 이름>:
   ```

### Mac(접속)

1. `tailscale status` 에 Windows PC 가 보이는지 본다.
2. 받은 토큰 파일을 확인한다. Mac 용 Tailscale 앱은 받은 파일을 `~/Downloads` 에 저장하고, CLI 만
   쓴다면 `tailscale file get ~/Downloads` 로 꺼낸다. 실제로 받은 그 파일 경로를 변수 하나에 담아
   (이름에 공백이 있어도 되게 따옴표로 쓴다) 읽는다. 예전 토큰이 남아 있으면 새 파일을 확인한 것처럼
   보이니 먼저 `WZ_MCP_TOKEN` 을 지운다. 읽기가 성공하고 값이 비어 있지 않을 때만 토큰을 내보낸 뒤 그
   파일만 지운다. 오류가 나면 다음 단계로 가지 않고 받은 파일을 다시 확인한다. 토큰을 명령줄에 직접
   치면 셸 기록에 남는다.

   ```sh
   unset WZ_MCP_TOKEN
   token_file="$HOME/Downloads/<받은 토큰 파일>"
   if token="$(cat "$token_file")" && [ -n "$token" ]; then
     export WZ_MCP_TOKEN="$token" && rm -- "$token_file"
   else
     echo "토큰 파일을 읽지 못했다: $token_file" >&2
   fi
   unset token
   ```

3. 길과 인증서를 본다. 데몬은 토큰을 Host 보다 먼저 보므로, 토큰 없이 `401` 이 나오면 연결과
   인증서까지만 맞은 것이다(`allowed_hosts` 는 아직 모른다). 연결이 안 되면 `tailscale serve status`
   를 본다.

   ```sh
   curl -s -o /dev/null -w '%{http_code}\n' https://<windows 이름>/mcp
   ```

4. 토큰을 넣어 `initialize` 를 보내 `allowed_hosts` 를 본다. `200` 이면 맞고, `403` 이면
   `allowed_hosts` 의 이름이 다르며, `401` 이면 토큰이 다르다. 헤더를 표준 입력으로 넘겨 토큰이
   프로세스 목록에 보이지 않게 한다.

   ```sh
   printf 'Authorization: Bearer %s\n' "$WZ_MCP_TOKEN" | curl -s -o /dev/null -w '%{http_code}\n' \
     -H @- -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
     -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"check","version":"0"}}}' \
     https://<windows 이름>/mcp
   ```

5. 3 절의 Claude Code 명령으로 붙고 `claude mcp list` 에서 연결됐는지 본다. 에이전트에게
   `wz_node_list` 를 `path` `""` 로 불러 달라고 해서 데이터 폴더 목록이 나오면 성공이다.
   `claude mcp add` 는 펼친 토큰을 Claude Code 사용자 설정 파일에 적으니 그 파일을 공유하지 않는다.
   토큰을 파일에 남기지 않으려면 3 절의 `.mcp.json` 처럼 `${WZ_MCP_TOKEN}` 으로 적고, 그 파일은
   커밋하지 않는다.

### 끄기·되돌리기

* Mac: `claude mcp remove wz`.
* Windows PC: `tailscale serve --https=443 --set-path=/ off`, `daemon.toml` 의 `enabled = false`, 데몬
  다시 띄우기.
  `wz daemon status` 에 `MCP HTTP: 꺼짐` 이 보이면 닫힌 것이다.
* 토큰이 새어 나갔으면 토큰 파일을 지우고 데몬을 다시 띄운다. 새 토큰이 생기고 예전 토큰은 401 이다.

토큰·기기 이름·tailnet 이름은 이슈·PR·채팅에 붙이지 않는다. 결과를 적을 때는 상태 코드와
도구 이름만 적는다.
