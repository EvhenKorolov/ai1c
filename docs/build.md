# Сборка из исходников

```
cargo test
cargo build --release --workspace
```

Нужны Rust 1.94+ и MSVC Build Tools. При ошибке `LNK1104` путь к проекту слишком длинный: задайте короткий
`CARGO_TARGET_DIR`, например `C:\t`.

## Запуск без установщика

Чтобы запустить без установщика, рядом с `ai1c.exe` положите:

| Папка | Что скачать |
|---|---|
| `engine` | [llama.cpp](https://github.com/ggml-org/llama.cpp/releases), сборка win-vulkan-x64, проверено на b13759 |
| `models` | [Qwen2.5-Coder 0.5B](https://huggingface.co/Qwen/Qwen2.5-Coder-0.5B-Instruct-GGUF/resolve/ebb2015119c907b064c512bf053e945850b5875f/qwen2.5-coder-0.5b-instruct-q4_k_m.gguf), [Qwen2.5-Coder 1.5B](https://huggingface.co/Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF/resolve/f86cb2c1fa58255f8052cc32aeede1b7482d4361/qwen2.5-coder-1.5b-instruct-q4_k_m.gguf), [Qwen2.5-Coder 7B](https://huggingface.co/Qwen/Qwen2.5-Coder-7B-Instruct-GGUF/resolve/13fb94bfda8c8cf22497dc57b78f391a9acb426a/qwen2.5-coder-7b-instruct-q4_k_m.gguf), [Qwen2.5-Coder 14B](https://huggingface.co/Qwen/Qwen2.5-Coder-14B-Instruct-GGUF/resolve/d0a692ef765eefbf2fabb130b3cb2e8917e3d225/qwen2.5-coder-14b-instruct-q4_k_m.gguf), [Qwen2.5-Coder 32B](https://huggingface.co/Qwen/Qwen2.5-Coder-32B-Instruct-GGUF/resolve/9d3053fce650fe1cdbdb75998c2a87add9d178ef/qwen2.5-coder-32b-instruct-q4_k_m.gguf), [Qwen3-Coder 30B](https://huggingface.co/unsloth/Qwen3-Coder-30B-A3B-Instruct-GGUF/resolve/b17cb02dd882d5b6ab62fc777ad2995f19668350/Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf). Нужны одна для чата и одна для дополнения |
| `bsl-language-server` | папка из [bsl-language-server_win.zip](https://github.com/1c-syntax/bsl-language-server/releases), проверено на 1.0.7 |

## Установщик

Установщик собирает `installer\build.ps1`: ему нужны [Inno Setup](https://jrsoftware.org/isinfo.php) 6.5+ и папка `dist`
с `ai1c.exe`, `engine`, `bsl-language-server` и `rdp` (`ai1c_rdp.dll` и `ai1c-agent.exe` из той же сборки). Результат: `target\installer`.

Обычная сборка записывает в программу пути вашей домашней папки. Для публикации уберите их, иначе `build.ps1` откажется:

```
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = "-C target-feature=+crt-static --remap-path-prefix=$env:USERPROFILE=~"
$env:CL = "/d1trimfile:$env:USERPROFILE\"
cargo build --release --workspace
```

## Проверки

Проверка на настоящих моделях и сервере:

```
$env:AI1C_HOME = "$PWD\dist"; cargo test real_ -- --ignored --nocapture --test-threads=1
```

Для отладки `ai1c --pid НОМЕР` ограничивает помощника одним процессом 1С.

## Что внутри

Движок: llama.cpp b13759 (сборка win-vulkan-x64, лицензия MIT). Модели: Qwen, лицензия Apache 2.0.
BSL Language Server 1.0.7, лицензия LGPL 3.0. Monaco Editor 0.52.2, лицензия MIT.
Тексты лицензий: [installer/licenses](../installer/licenses).
