#!/usr/bin/env bash
# Gera os instaladores do app do LoginHUB (Tauri 2) em INSTALADORES (padrão /mnt/nvme2tb/instaladores/loginhub, fora do git).
#
#   desktop/build.sh --testar   # gera os ícones (1ª vez) e roda os testes do Rust no Mac
#   desktop/build.sh --mac      # testa e gera o .dmg universal (Intel + Apple), compilado no Mac por ssh
#   desktop/build.sh --android  # gera o .apk assinado, na imagem Docker astralwave-android-builder
#
# O Windows (.exe) sai pelo workflow .github/workflows/desktop-windows.yml (GitHub Actions, windows-latest).
# Mac: Rust e `cargo install tauri-cli --version '^2' --locked` já instalados; o .app sai com assinatura ad-hoc
# (signingIdentity "-"): o macOS avisa na 1ª abertura, botão direito > Abrir.
# Android: mesma imagem e mesma chave de assinatura do app do artista (~/.config/astralwave-android, backup obrigatório).
set -euo pipefail
AQUI=$(cd "$(dirname "$0")" && pwd)
MAC=${MAC_SSH:-mac}
DESTINO=${DESTINO:-/mnt/nvme2tb/instaladores/loginhub}
REMOTO='~/loginhub-desktop-build'
VERSAO=$(sed -n 's/^version = "\(.*\)"/\1/p' "$AQUI/src-tauri/Cargo.toml" | head -1)
NOME="loginhub-$VERSAO"
PREPARA='export PATH=$HOME/.cargo/bin:/usr/local/bin:/opt/homebrew/bin:$PATH'
mkdir -p "$DESTINO"

modo=${1:-}
case "$modo" in --testar | --mac | --android) ;; *) echo "uso: $0 --testar | --mac | --android"; exit 2 ;; esac

if [ "$modo" = "--android" ]; then
  CACHE=$HOME/.cache/astralwave-android
  CHAVE=${CHAVE_ANDROID:-$HOME/.config/astralwave-android}
  mkdir -p "$CACHE"/{home,cargo-registry,cargo-git}
  rodar() { # --rm: some no fim (Regra 1). A chave entra só-leitura, a senha pelo --env-file (600).
    docker run --rm --label awl.painel=ignorar --user "$(id -u):$(id -g)" -e HOME=/cache/home \
      -v "$AQUI":/app -v "$CACHE":/cache \
      -v "$CACHE/cargo-registry":/opt/cargo/registry -v "$CACHE/cargo-git":/opt/cargo/git \
      -v "$CHAVE":/keys:ro --env-file "$CHAVE/keystore.env" \
      -w /app astralwave-android-builder "$@"
  }
  # O projeto Android é gerado (src-tauri/gen, fora do git): nasce na primeira vez e ganha a assinatura pela chave.
  if [ ! -d src-tauri/gen/android ]; then
    echo "▶ tauri android init"
    (cd "$AQUI" && rodar tauri android init --ci)
  fi
  # O `tauri android init` deixa o logo padrão do Tauri em gen/: o ícone do app (icons/android) entra por cima em todo build.
  RES=$AQUI/src-tauri/gen/android/app/src/main/res
  rm -f "$RES"/drawable/ic_launcher_background.xml "$RES"/drawable-v24/ic_launcher_foreground.xml
  cp -r "$AQUI"/src-tauri/icons/android/. "$RES"/
  GRADLE=$AQUI/src-tauri/gen/android/app/build.gradle.kts
  if ! grep -q 'KEYSTORE_FILE' "$GRADLE"; then
    echo "▶ assinatura no gradle"
    python3 -I - "$GRADLE" <<'PY'
import re, sys
p = sys.argv[1]
s = open(p).read()
assinatura = """    // Assinatura pela chave em ~/.config/astralwave-android (fora do git): o build.sh --android passa
    // KEYSTORE_FILE, KEYSTORE_PASS, KEY_ALIAS e KEY_PASS. Sem elas o release sai sem assinatura.
    signingConfigs {
        create("astralwave") {
            System.getenv("KEYSTORE_FILE")?.let {
                storeFile = file(it)
                storePassword = System.getenv("KEYSTORE_PASS")
                keyAlias = System.getenv("KEY_ALIAS")
                keyPassword = System.getenv("KEY_PASS")
            }
        }
    }
"""
s = s.replace("    buildTypes {", assinatura + "    buildTypes {", 1)
s = re.sub(r'(getByName\("release"\) \{\n)', r'\1            if (System.getenv("KEYSTORE_FILE") != null) signingConfig = signingConfigs.getByName("astralwave")\n', s, count=1)
open(p, "w").write(s)
PY
  fi
  echo "▶ Android (.apk)"
  (cd "$AQUI" && rodar tauri android build --apk --ci --target aarch64 --target armv7 --target x86_64)
  install -m 644 "$AQUI/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk" "$DESTINO/$NOME-android.apk"
  echo "  ✔ $DESTINO/$NOME-android.apk ($(du -h "$DESTINO/$NOME-android.apk" | cut -f1))"
  exit 0
fi

echo "▶ enviando o código para $MAC"
ssh "$MAC" "rm -rf $REMOTO && mkdir -p $REMOTO"
tar -C "$AQUI" --exclude=src-tauri/target --exclude=src-tauri/gen -cf - . | ssh "$MAC" "tar -C $REMOTO -xf -"

echo "▶ ícones (se faltar o icon.icns) e testes do Rust"
ssh "$MAC" "$PREPARA; cd $REMOTO \
  && { [ -f src-tauri/icons/icon.icns ] || cargo tauri icon src-tauri/icons/fonte-1024.png -o src-tauri/icons; } \
  && cd src-tauri && cargo test"
# Os ícones gerados voltam para o repositório (são código-fonte do app).
ssh "$MAC" "tar -C $REMOTO/src-tauri -cf - icons" | tar -C "$AQUI/src-tauri" -xf -
[ "$modo" = "--testar" ] && { echo "✔ testes ok"; exit 0; }

echo "▶ macOS universal (.dmg)"
ssh "$MAC" "$PREPARA; cd $REMOTO \
  && rustup target add x86_64-apple-darwin aarch64-apple-darwin >/dev/null \
  && CI=true caffeinate -dimsu cargo tauri build --target universal-apple-darwin --bundles dmg"
ssh "$MAC" "cat $REMOTO/src-tauri/target/universal-apple-darwin/release/bundle/dmg/*.dmg" > "$DESTINO/$NOME-macos-universal.dmg"
chmod 644 "$DESTINO/$NOME-macos-universal.dmg"
echo "  ✔ $DESTINO/$NOME-macos-universal.dmg ($(du -h "$DESTINO/$NOME-macos-universal.dmg" | cut -f1))"
