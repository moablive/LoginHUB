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
| 4 | Login. **Feito (4a, 4b e 4c), com paridade fechada contra a Node** — 95 passos (e-mail/senha, master sem 2FA, 2FA TOTP e recuperação, lista negra, refresh, logout, piso, delegação, link de senha), 67 (conta de CPF: vagas, aparelho confiável, liberação, Telegram, biometria obrigatória e QR) e 59 (código de login por e-mail como 1º e 2º fator, código de artista), sempre com o estado do banco igual (`rust/paridade/login*.ts`). Também portados: envio de e-mail pelo SMTP (`email.rs`), aviso por e-mail do 2FA e webhooks de bloqueio e de pedido de liberação. **Antes da troca:** passar `SMTP_*` ao container Rust (hoje ele só registra no log, como a Node sem SMTP) e testar o envio real uma vez. Falta no login, na fase 5: aprovar o QR no celular e entrar/cadastrar pela biometria (WebAuthn). Falta na fase 6: gerar, mostrar, reenviar e revogar o código de artista e o lado do admin da liberação | feito |
| 5 | Passkeys (WebAuthn). **Feito, com paridade fechada contra a Node (132 passos, 0 diferenças, estado do banco igual)**: passkey da conta (cadastro, login, lista, remoção, limite), entrada pelo cofre (Ed25519), login pela digital do master, biometria do celular liberado, vincular dispositivo pelo link e aprovação do QR pelo celular (`webauthn.rs` confere atestado `none` e assinatura ES256/EdDSA/RS256 sem biblioteca de alto nível; `passe.rs` guarda o desafio de uso único). O QR e o link do admin (criar, cancelar, desvincular) e o cadastro da digital do master são do lado admin e entram na fase 6 | feito |
| 6 | Administração: apps, categorias, usuários, operadores, bloqueios, aparelhos liberados, organizações | a fazer |
| 7 | Vendas: planos, assinaturas (Mercado Pago), afiliados, serviço; e-mail e Telegram | a fazer |
| 8 | App (Tauri) usando núcleo + sync + chaveiro; `.dmg` e `.apk` | a fazer |
| 9 | Tela em Rust (Leptos/Dioxus) no lugar do Vue (decisão: reavaliar ao chegar aqui) | a fazer |
| 10 | Troca: backup, rota 7 da Cloudflare → contêiner Rust, apagar TypeScript, reinstalar app | só com o "pode" do dono |

Paridade: `~/sh/loginhub-api-rs-*.sh` (Node na 3005 × Rust na 3007, mesmo banco).
