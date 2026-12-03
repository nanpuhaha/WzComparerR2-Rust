# Run Lua scripts

Users execute a Lua expression or script and view the returned values and output.

## Sub-features

- `lua-desktop` executes code in the GUI console.
- `lua-cli` runs a Lua file and reports the result as JSON.

## How to get to it (user POV)

Expand **LuaConsole (실행)** and choose **Run**. Use `wz lua-run SCRIPT --json` from the terminal.

## Driving it with the desktop and wz CLI

- **Desktop.** Replace the script with `return 1+2, 'lua'` and choose **Run**. Capture the script and returned values `3` and `lua` in the output panel.
- **CLI.** Write `"return 1+2, 'lua'" | Set-Content -Encoding ASCII (Join-Path $work 'verify.lua')`. Run `& $cli lua-run (Join-Path $work 'verify.lua') --json`. Capture exit zero and inspect JSON for the two returned values in order.

## Gotchas

- **LuaConsole (문법 강조)** is the syntax-highlighting surface. Execute the script in **LuaConsole (실행)** for runtime proof.
- Use a disposable script directory when a journey needs Lua module loading.
