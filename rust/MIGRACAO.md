# Migração do LoginHUB para Rust (início 21/12/2026)

Meta do dono (22/12/2026): o LoginHUB inteiro em Rust, sem TypeScript. Regra de ouro: **cada rota só conta como pronta
depois de comparada com a da API Node** (mesmo status e mesmo corpo). O TypeScript só é apagado e a produção só é
trocada no fim, com backup e o "pode" explícito do dono.

| Fase | O quê | Estado |
|---|---|---|
| 0 | Núcleo (cripto, TOTP, pareamento), SQLite, API do cofre por máquina, CLI `hub-pass-rs` | feito, paridade provada |
| 1 | Sessão na API: chave master, JWT master e de usuário de app | feito (9 cenários) |
| 2 | Escrita condicional `se_versao` + `loginhub-sync` (fila offline, conflito) | feito |
| 3 | Resto do cofre: estado, conta, membros, giro de chave, máquinas, digitais, anexos, envios por link, limites de taxa — **feito, 136 passos idênticos à Node** (`rust/paridade/cofre.ts`). Falta só `conta-do-app` (depende do 2FA, fase 4) | feito |
| 4 | Login. **4a feita, 95 passos e estado do banco idênticos à Node** (`rust/paridade/login.ts`): e-mail/senha, master, 2FA TOTP e códigos de recuperação, lista negra, refresh, logout, piso de sessão, delegação ao bot, link de senha, `conta-do-app`. **4b feita, 67 passos e estado do banco idênticos** (`rust/paridade/login-cpf.ts`): conta de CPF, vagas de aparelho, aparelho confiável, liberação pelo admin, Telegram do bot, biometria obrigatória e QR (criar e trocar por sessão). Falta da 4b, na fase 5: aprovar o QR e cadastrar/entrar com a biometria (WebAuthn); na fase 6: o lado do admin (liberar/recusar); na fase 7: o webhook de pedido de liberação. **4c** (a fazer): código de artista e código de login por e-mail (precisa do envio de e-mail, fase 7); também faltam o aviso por e-mail ao ativar/desativar o 2FA e o webhook de bloqueio. Hoje esses caminhos respondem 501 | 4a e 4b feitas |
| 5 | Passkeys (WebAuthn): usuários, master, entradas, vínculos por QR | a fazer |
| 6 | Administração: apps, categorias, usuários, operadores, bloqueios, aparelhos liberados, organizações | a fazer |
| 7 | Vendas: planos, assinaturas (Mercado Pago), afiliados, serviço; e-mail e Telegram | a fazer |
| 8 | App (Tauri) usando núcleo + sync + chaveiro; `.dmg` e `.apk` | a fazer |
| 9 | Tela em Rust (Leptos/Dioxus) no lugar do Vue (decisão: reavaliar ao chegar aqui) | a fazer |
| 10 | Troca: backup, rota 7 da Cloudflare → contêiner Rust, apagar TypeScript, reinstalar app | só com o "pode" do dono |

Paridade: `~/sh/loginhub-api-rs-*.sh` (Node na 3005 × Rust na 3007, mesmo banco).
