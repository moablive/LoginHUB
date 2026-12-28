# Extensão do LoginHUB (Chrome, Edge e Brave)

Faz no navegador o que o Proton Pass faz, mas com o cofre do LoginHUB: oferece o login do site, preenche usuário e senha e mostra o
código 2FA com a contagem regressiva (painel no canto da página, igual ao do Proton Pass).

- **Entrada**: pareamento como o `hub-pass`. No popup, "Conectar ao LoginHUB" mostra um código; no cofre (`/cofre?aprovar=CÓDIGO`)
  você aprova a máquina uma vez, escolhendo os cofres que ela abre. Revogar a máquina no cofre desliga a extensão.
- **Criptografia**: o mesmo núcleo do `hub-pass` (`rust/loginhub-core`) compilado para WebAssembly (`wasm/`). Os logins abertos ficam só
  na memória do navegador (`storage.session`); a chave da máquina fica no `storage.local` da extensão, como o `sessao.json` do hub-pass.
- **Segurança da página**: a senha só vai para a página quando você clica em Preencher e só para o site do item (domínio igual).
  O popup nunca recebe a senha até você copiar.
- **Código**: TypeScript em `src/` (fundo, página, popup), Rust em `wasm/`.

## Gerar e instalar

```
docker build -f extensao/Dockerfile --target saida --output type=local,dest=<pasta> .   # na pasta do LoginHUB
```

`~/sh/loginhub-extensao-build.sh` faz isso e leva a pasta ao Mac (`~/LoginHUB-extensao`). No Chrome/Edge/Brave: `chrome://extensions` →
Modo do desenvolvedor → **Carregar sem compactação** → escolher a pasta.

O manifesto leva a chave pública (`key`), então o ID da extensão é sempre `difclelhknjpakogfgaomohgcdeaafph`, em qualquer pasta ou máquina. Esse ID está em `CORS_EXTRA_ORIGINS` do `.env` do hub (a API só aceita origens conhecidas).
