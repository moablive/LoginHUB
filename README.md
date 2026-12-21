<div align="center">

<img src="logo.png" alt="LoginHUB" width="128" height="128" />

# LoginHUB

**Plataforma de autenticação e gestão de identidade centralizada da Astral Wave Label**

<img src="https://skillicons.dev/icons?i=ts,vue,vite,tailwind,nodejs,express,postgres,docker,nginx,git&perline=10" />

<br/><br/>

[![Status](https://img.shields.io/badge/status-em%20produção-success)](https://loginhub.astralwavelabel.com)
[![PWA](https://img.shields.io/badge/pwa-enabled-blueviolet)]()
[![Theme](https://img.shields.io/badge/theme-Dracula%20Dark%20%2F%20Light-purple)]()
[![JWT](https://img.shields.io/badge/auth-JWT%20%2B%20Magic%20Link-blue)](#-fluxo-de-autenticação-e-regras-de-negócio)
[![Monorepo](https://img.shields.io/badge/npm-workspaces-CB3837?logo=npm&logoColor=white)](#-estrutura-do-monorepo)
[![License](https://img.shields.io/badge/license-private-lightgrey)]()

[**🌐 UI Pública**](https://loginhub.astralwavelabel.com/login) &nbsp;•&nbsp;
[**🔌 API Pública**](https://loginhub.astralwavelabel.com/api) &nbsp;•&nbsp;
[**📖 Endpoints**](#-endpoints-da-api) &nbsp;•&nbsp;
[**🔄 Integração**](#-integração-em-um-app-cliente-ex-moneyapp) &nbsp;•&nbsp;
[**🚢 Redeploy**](#-script-de-redeploy-redeploysh)

</div>

---

## 📌 Sobre o projeto

O **LoginHUB** é a plataforma de **identidade central** que autentica os usuários de todos os ecossistemas e aplicações da infraestrutura Astral Wave Label (MoneyAPP, LifeDash, e outros clientes). 

Cada usuário pertence a um **aplicativo (tenant)** com um nível de acesso (`role`). O sistema oferece suporte **multi-tenant real**: o mesmo e-mail pode ser cadastrado em aplicativos distintos de forma totalmente isolada.

Todo o ciclo de vida da conta — convite por e-mail, primeiro acesso via **Magic Link**, desambiguação de tenant no login, redefinição de senha, alteração de status e renovação transparente de sessão — é gerenciado de forma centralizada pelo LoginHUB.

### Principais Capacidades

| Recurso | Status | Descrição |
|---|---|---|
| 🔑 Login com E-mail + Senha (JWT 24h) | ✅ | Autenticação centralizada com emissão de token JWT válido por 24 horas. |
| 🔀 Desambiguação Multi-Tenant | ✅ | E-mail único por aplicativo. Se um e-mail existir em múltiplos apps, a API orienta a escolha do app ou desambigua pela senha (`AMBIGUOUS_EMAIL`). |
| 🪄 Magic Link (1º Acesso & Reset) | ✅ | Criação de conta e reset de senha utilizam Magic Link de uso único (JWT 24h, autoinvalidado pelo claim `pwf`) em substituição a senhas temporárias. |
| 🔐 2FA por TOTP | ✅ | Segundo fator compatível com Google Authenticator, Authy, 1Password e Microsoft Authenticator. Secret cifrado em AES-256-GCM, 10 códigos de recuperação, rate limit por conta e corte de sessões na ativação. Ver fluxo 6️⃣. |
| 🔄 Refresh Session (Sliding 7d) | ✅ | Renovação contínua do JWT com grace period de até 7 dias após a expiração. |
| 👥 Multi-Tenant Isolado | ✅ | Cada aplicativo possui seus próprios usuários, configurações, logos e URLs de integração. |
| 🛡️ 5 Níveis de Acesso | ✅ | Níveis padronizados: `master` / `admin` / `operador` / `user` / `suporte`. O `operador` entrou em 17/09/2026 para o Sul Alimentos (balcão: estoque e tabelas, sem financeiro nem administração); app que não o trata deve tratá-lo como `user`. |
| 🚦 Gestão Granular de Status | ✅ | Controle de status em apps (`ativo`/`inativo`) e usuários (`ativo`/`inativo`/`bloqueado`). |
| 📧 Envio Automático por E-mail (SMTP) | ✅ | Disparo de convites e links de acesso via templates HTML personalizáveis. |
| 🔗 URLs de Integração (`bot_url` / `platform_url`) | ✅ | Suporte a links diretos para bots (Telegram/WhatsApp) e plataformas web por aplicativo. |
| 🏷️ Categorias e ordem dos aplicativos | ✅ | O painel agrupa os apps em categorias e ordena cada um com setas (subir/descer). A ordem mora no banco (`categorias`, `aplicativos.ordem`); ver [Categorias](#categorias-grupos-de-apps-do-painel). |
| 🎨 Dracula Dark Mode & Light Mode | ✅ | Alternância dinâmica de tema na UI com suporte nativo ao Dracula Theme. |
| 📱 PWA Funcional | ✅ | Frontend instalável como Progressive Web App (Service Worker + Web App Manifest). |
| 🚢 Script de Deploy Automatizado | ✅ | Script `./redeploy.sh` na raiz para deploy interativo ou via CLI com Docker Compose. |
| 🤝 Convite com Provisionamento no App | ✅ | Apps que guardam dados próprios do usuário (CPF, comissão) criam o cadastro deles e o acesso no hub numa operação só. Ver fluxo 5️⃣. |
| 🔥 Hot Reload no Docker | ✅ | O código vem do host por bind mount: salvar um arquivo reflete no container, sem rebuild. |
| 🏷️ Aviso de Nova Versão | ✅ | O painel compara a própria versão com a do `GET /api` e oferece recarregar quando sai deploy. Badge `v1.0.1` no canto. Ver [Versionamento](#-versionamento-e-aviso-de-nova-versão). |
| 🏢 Admins de organização | ✅ | Desde 19/11/2026 (v1.2.0): o master (ou outro admin) **convida admin de uma organização** pelo botão "Convidar admin"; ele entra pela aba Administrador do login (e-mail + senha + Google Authenticator) e vê só os apps da organização dele. Ver [Admins de organização](#-admins-de-organização-desde-19112026). |

---

## 🧱 Arquitetura

A API e a UI do LoginHUB rodam em containers Docker na rede interna `awl_network`, **com hot reload**: o código vem do host por bind mount, não da imagem. O dev server do Vite serve o painel e atua como proxy reverso, roteando as chamadas `/api` para o backend (papel que era do Nginx). Um terceiro container mantém os `packages/*` em `tsc --watch`, alimentando os outros dois.

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                             USUÁRIO FINAL                                   │
│            (Acessa MoneyAPP, LifeDash ou o LoginHUB Admin UI)               │
└──────────────────────────────────────┬──────────────────────────────────────┘
                                       │
                                       ▼
┌─────────────────────────────────────────────────────────────────────────────┐
│                           LOGINHUB FRONTEND (UI)                            │
│  ┌───────────────────────────────────────────────────────────────────────┐  │
│  │ Vue 3 + Vite + Tailwind (tokens Apple HIG) + PWA instalável          │  │
│  │ (Dashboard, Gestão de Tenants, Usuários, Convites & Magic Links)      │  │
│  └───────────────────────────────────┬───────────────────────────────────┘  │
│                                      │ /api (Proxy do Vite dev server)      │
│                                      ▼                                      │
│                           LOGINHUB BACKEND (API)                            │
│  ┌───────────────────────────────────────────────────────────────────────┐  │
│  │ Express + JWT + Drizzle ORM + SMTP Client                             │  │
│  │ /auth/* (login, refresh, setup-password)                             │  │
│  │ /admin/* (apps, users, status, reset-password)                        │  │
│  └───────────────────────────────────┬───────────────────────────────────┘  │
└──────────────────────────────────────┼──────────────────────────────────────┘
                                       │
                                       ▼
                    ┌────────────────────────────────────┐
                    │ PostgreSQL Database (login_hub)    │
                    │ - aplicativos (bot_url, platform)  │
                    │ - usuarios (unique: email + app)   │
                    │ - niveis_acesso                    │
                    └────────────────────────────────────┘
```

---

## 📂 Estrutura do Monorepo

O projeto é estruturado como um monorepo gerenciado via **NPM Workspaces**, compilado na ordem topológica: `schema → database → api-client → middlewares → services → api → ui`.

```
LoginHUB/
├── apps/
│   ├── api/                      # Express + JWT + Drizzle (porta 3000 interna / 3005 externa)
│   │   ├── src/
│   │   │   ├── app.ts            # Configuração de Express & Middlewares
│   │   │   ├── server.ts         # Bootstrap do servidor HTTP
│   │   │   ├── routes/           # Rotas /auth e /admin
│   │   │   └── controllers/      # Handlers HTTP (AuthController, AppController, UserController)
│   │   ├── Dockerfile
│   │   └── docker-compose.yml
│   └── ui/                       # Vue 3 + Vite + PWA (porta 80 interna / 3006 externa)
│       ├── nginx.conf            # Proxy reverso (/api → server_loginhub_backend:3000)
│       ├── src/
│       │   ├── pages/            # LoginPage, DashboardPage, AppUsersPage, CreateAppPage, SetupPasswordPage, Enroll2FAPage
│       │   ├── components/ui/    # Sistema de design Apple HIG (UiButton, UiTextField, UiSheet, UiAlert, UiNavBar, UiSection…)
│       │   ├── components/       # apps/, users/, integration/, seguranca/, AuthShell, StatusButton, ThemeToggle
│       │   ├── templates/emails/ # Templates TS → HTML para disparo de convites
│       │   ├── features/pwa/     # useInstalarPwa + InstallBanner (oferta de instalação)
│       │   └── features/version/ # useVersionCheck + UpdateBanner + VersionBadge
│       ├── Dockerfile
│       └── docker-compose.yml
├── packages/
│   ├── schema/                   # Drizzle Table Schemas, Unique Constraints, Interfaces DTOs
│   ├── database/                 # Pool de conexão PostgreSQL + Client Drizzle
│   ├── api-client/               # Cliente Axios com interceptor de Auto-Refresh (single-flight)
│   ├── auth-kit/                 # Fonte canônica da integração, copiada para os apps clientes
│   ├── middlewares/              # authMiddleware, adminMiddleware, CORS, Métricas
│   └── services/                 # AuthService, AppService, UserService, EmailService
├── scripts/
│   ├── bump-version.mjs          # VERSION → APP_VERSION/APP_BUILD_DATE no .env
│   ├── sync-auth-kit.sh          # Distribui o auth-kit para os apps clientes
│   └── 2fa-enroll.sh
├── VERSION                       # Fonte da verdade da versão de build (versionada)
├── docker-compose.yml            # Compose principal da raiz (subição combinada de API + UI)
├── redeploy.sh                   # Script de redeploy interativo/automatizado
└── .env                          # Variáveis de ambiente
```

---

## 🚀 Setup Local e Desenvolvimento

### Pré-requisitos
- Docker & Docker Compose (v2)
- Rede Docker `awl_network` criada (`docker network create awl_network`)
- Banco PostgreSQL acessível em `server_db_postgres` na rede `awl_network`

### 🔥 Hot Reload (stack padrão)

O `docker-compose.yml` da raiz sobe o projeto **com hot reload**. O código não
vem da imagem: vem do host, por bind mount (`.:/app`). Salvar um arquivo no
editor já reflete no container — sem `--build`, sem restart manual.

```bash
docker compose --env-file .env up -d --build
```

São três serviços, todos a partir da mesma imagem `loginhub-base` (Dockerfile da raiz):

| Serviço              | Container                   | O que roda                          | Reage a                       |
|----------------------|-----------------------------|-------------------------------------|-------------------------------|
| `login-hub-packages` | `server_loginhub_packages`  | `tsc --watch` dos packages          | `packages/*/src`              |
| `login-hub-api`      | `server_loginhub_backend`   | `ts-node-dev --respawn`             | `apps/api/src`, `packages/*/dist` |
| `login-hub-ui`       | `server_loginhub_frontend`  | `vite` dev server (HMR no browser)  | `apps/ui/src`, `packages/*/dist` |

Por que o serviço de packages existe: os `packages/*` publicam `dist/`
(`main: dist/index.js`), então nem a API nem a UI enxergam uma alteração em
`packages/*/src` antes do `tsc` rodar. Ele faz o build inicial, marca
`/tmp/packages-ready` — o healthcheck que segura o `depends_on` dos outros dois
— e fica em watch.

#### Portas

A URL do túnel Cloudflare usa o **nome do container + porta interna**; a porta
do host serve só para debug direto na máquina.

| Container                  | Porta interna (túnel) | Porta do host (debug) |
|----------------------------|-----------------------|------------------------|
| `server_loginhub_backend`  | **3000**              | 3005                   |
| `server_loginhub_frontend` | **80**                | 3006                   |

> O Vite escuta na **80** de propósito: é a mesma porta que o Nginx usava, então
> a rota do túnel (`server_loginhub_frontend:80`) continua valendo sem mexer no
> painel da Cloudflare.

#### Detalhes que fazem o hot reload funcionar

- **`node_modules` como volume anônimo.** O host é glibc (Manjaro) e o container
  é Alpine/musl. Se o `node_modules` do host cobrisse o do container, o binário
  nativo do rollup seria o errado e o Vite morreria no boot. Por isso o
  `docker-compose.yml` declara um volume anônimo para cada `node_modules` e o
  `Dockerfile` remove o `package-lock.json` antes do `npm install`.
- **Workspace novo em `apps/` ou `packages/` = linha nova na âncora
  `x-monorepo-volumes`.** A lista tem um item por workspace, inclusive os que
  não têm dependência própria e os que ficam fora do `build:packages` — é o caso
  do `auth-kit`, que só é copiado para os apps clientes pelo
  `scripts/sync-auth-kit.sh`. Descobrir meses depois qual pacote passou a ter
  binário nativo custa mais do que manter a lista completa:
  ```bash
  ls -d apps/*/ packages/*/     # a lista que a âncora tem que cobrir
  ```
- **Trocou dependência? Recrie os volumes.** Volume anônimo sobrevive a
  `up -d`. Depois de mexer em qualquer `package.json`:
  ```bash
  npm run docker:rebuild
  ```
- **HMR atrás do túnel.** O browser fala HTTPS/443 com a Cloudflare, não a 80
  interna do Vite. As variáveis `VITE_HMR_CLIENT_PORT=443` e
  `VITE_HMR_PROTOCOL=wss` (definidas no compose) informam isso ao client de HMR.
  Sem elas a página funciona, mas exige F5 a cada alteração.
- **Proxy `/api`.** Painel e API dividem o mesmo hostname
  (`VITE_API_URL=<host>/api`). O desvio, que era do `apps/ui/nginx.conf`, agora
  é `server.proxy` em `apps/ui/vite.config.ts`.

#### Troubleshooting

**O painel não reflete as alterações / continua com a versão antiga**

Antes desta mudança a UI era um bundle estático servido por nginx, e o
`vite-plugin-pwa` registrou um **service worker** no browser de quem já usava o
painel. Esse service worker continua no controle da página e serve o app do
cache — o HMR não alcança uma aba que sequer está falando com o dev server.

É de uma vez só, na primeira visita depois da troca nginx→vite:

```
Ctrl+Shift+R  (ou Cmd+Shift+R no Mac)
```

Se persistir, DevTools → Application → Service Workers → *Unregister*, e recarregue.

> Vale para **qualquer pessoa** que já usava o painel, não só para quem está
> desenvolvendo. Se alguém relatar "o painel não atualizou", é isto.

**403 `Blocked request. This host is not allowed.` no domínio público**

O Vite recarrega o próprio config quando o `vite.config.ts` muda (basta o mtime
mudar — um `tsc -b --force` já provoca isso) e loga `server restarted`. Foi
observado **uma vez** o servidor voltar desse restart sem aplicar o
`allowedHosts: true`, caindo no default `[]` e passando a responder 403 para o
domínio público — enquanto `http://IP:3006` continuava 200, porque o Vite não
faz host check para localhost/IP.

Sintoma e correção:

```bash
# confirma: local responde, público não
curl -s -o /dev/null -w '%{http_code}\n' http://localhost:3006/
curl -s -o /dev/null -w '%{http_code}\n' https://loginhub.astralwavelabel.com/

# correção — restart limpo do container recarrega o config corretamente
docker restart server_loginhub_frontend
```

Não foi possível reproduzir depois (restart por `touch` e por `tsc -b --force`
voltaram corretos), então a causa raiz segue em aberto. A variável
`__VITE_ADDITIONAL_SERVER_ALLOWED_HOSTS` **não** resolve — foi testada no estado
degradado e o 403 permanece.

### Build Local (Desenvolvimento sem Docker)

```bash
# 1. Instalar dependências de todos os workspaces
npm install

# 2. Subir packages (watch) + API + UI num terminal só
npm run dev
```

> `npm run dev` na raiz roda os três em paralelo via `concurrently`. Fora do
> Docker, o proxy `/api` do Vite aponta para `http://localhost:3000` — ajuste com
> `API_PROXY_TARGET` se a API estiver em outro endereço.

Para gerar os artefatos compilados (o que o build de produção faz):

```bash
npm run build
```

> ⚠️ **Atenção**: O comando `npm run build` na raiz executa os builds na sequência
> de dependência correta (`schema → database → api-client → middlewares →
> services → api → ui`). Não utilize `npm run build --workspaces` diretamente
> para evitar falhas de compilação por referência cruzada.

### Voltando para imagem imutável (sem bind mount)

Os Dockerfiles de produção continuam versionados e **não** são usados pelo
compose atual:

- `apps/api/Dockerfile` — API compilada, `node dist/server.js`
- `apps/ui/Dockerfile` + `apps/ui/nginx.conf` — bundle estático servido por Nginx

Para reusá-los, aponte o `build.dockerfile` de cada serviço no
`docker-compose.yml` e remova a linha `.env` do `.dockerignore` (o Dockerfile da
UI faz `COPY .env`).

---

## 🚢 Script de Redeploy (`redeploy.sh`)

O LoginHUB disponibiliza o utilitário `./redeploy.sh` na raiz para simplificar o gerenciamento dos containers em produção:

```bash
# Menu interativo (exibe opções para escolher packages, api, ui ou todos)
./redeploy.sh

# Republicar apenas um serviço específico
./redeploy.sh packages
./redeploy.sh api
./redeploy.sh ui

# Republicar API e UI sem rebuildar imagens
./redeploy.sh --no-build api ui

# Derrubar containers antigos e recriar do zero
# (o -v embutido remove os volumes anônimos de node_modules — é o que usar
#  quando alguma dependência mudou)
./redeploy.sh --down

# Atualizar imagens base e limpar imagens dangling
./redeploy.sh --pull --prune

# Recriar um serviço SEM incrementar a versão de build
./redeploy.sh --no-bump ui
```

> **Todo redeploy incrementa a versão** (`scripts/bump-version.mjs`) antes do
> `up`, e é isso que acende o aviso de "nova versão disponível" no painel de
> quem está com a aba aberta. Use `--no-bump` só quando estiver recriando um
> container sem código novo. Ver [Versionamento](#-versionamento-e-aviso-de-nova-versão).

---

## 🏷️ Versionamento e Aviso de Nova Versão

Toda aba aberta do painel envelhece: quem deixou o LoginHUB aberto ontem continua
executando o build de ontem — chamando rota que mudou, com bug já corrigido — até
alguém fechar a aba. Este mecanismo avisa e deixa a pessoa decidir quando
recarregar. Recarregar sozinho jogaria fora um convite meio preenchido.

### A cadeia, de ponta a ponta

```
VERSION (1.0.1)  ← fonte da verdade, versionada no git
   │
   │  npm run docker:deploy
   ▼
scripts/bump-version.mjs → 1.0.2 + APP_BUILD_DATE=<ISO>
   │
   └──▶ .env  (APP_VERSION, APP_BUILD_DATE)
             │
             │  docker compose --env-file .env up -d
             ▼
   ┌──────────────────────────┬───────────────────────────────┐
   │ server_loginhub_backend  │ server_loginhub_frontend      │
   │ APP_VERSION              │ VITE_APP_VERSION              │
   ▼                          ▼
GET /api  →                   o vite dev server injeta a string
{ version, buildDate }        em import.meta.env
   │                          │
   └────────────┬─────────────┘
                ▼
     useVersionCheck  (compara os dois lados a cada 5 min)
                │  versão diverge?
                ▼
     UpdateBanner → "Nova versão disponível"  [Depois] [Atualizar agora]
```

O que faz funcionar: **as duas pontas nascem do mesmo número**. Se divergirem,
houve deploy — não é heurística, é fato.

### Os arquivos

| Arquivo | Papel |
|---|---|
| `VERSION` | fonte da verdade — `1.0.1\n`, versionado |
| `scripts/bump-version.mjs` | incrementa e espelha `APP_VERSION`/`APP_BUILD_DATE` no `.env` |
| `docker-compose.yml` | entrega `APP_VERSION` à api e `VITE_APP_VERSION` à ui |
| `apps/api/src/app.ts` | `GET /api` devolve `version` e `buildDate` |
| `apps/ui/src/features/version/useVersionCheck.ts` | pergunta à API, compara, expõe `versaoNova` |
| `apps/ui/src/features/version/UpdateBanner.tsx` | o cartão no canto |
| `apps/ui/src/features/version/VersionBadge.tsx` | `v1.0.1` no canto inferior esquerdo |

### Como versionar

```bash
npm run version:bump      # 1.0.1 -> 1.0.2  (patch)
npm run version:minor     # 1.0.9 -> 1.1.0
npm run version:major     # 1.1.4 -> 2.0.0
npm run docker:deploy     # faz o bump E sobe — é o caminho normal
```

O bump está **dentro** do `docker:deploy` de propósito. Deploy sem bump é o modo
mais fácil de o mecanismo inteiro virar decoração.

> Para fixar um número: `node scripts/bump-version.mjs --set 2.0.0`.

### Deploy pelo painel do servidor

A Central de Deploys do `server/dashboard` **não** usa o `./redeploy.sh` daqui:
ela roda o `redeploy.sh` genérico do painel, que descobre a stack pelo
`docker-compose.yml` (aparece como `server/LoginHUB`) e executa
`docker compose --env-file .env up -d --build` nesta pasta. Não há `shared.env`
acima, então a camada de variáveis é idêntica à do script local.

Até 29/08/2026 esse caminho **não bumpava**: deploy pelo painel subia com a
versão anterior e o aviso de "nova versão disponível" ficava mudo. Hoje o script
genérico roda `node scripts/bump-version.mjs` quando a stack tem o arquivo,
antes do compose — o comportamento passou a ser o mesmo dos dois caminhos.

| Caminho | Bumpa? |
|---|---|
| `npm run docker:deploy` | sim |
| `./redeploy.sh` (daqui) | sim, salvo `--no-bump` |
| Central de Deploys do painel | sim, salvo o checkbox "sem bump de versão"; `--dry-run` nunca bumpa |

> Depois de um deploy pelo painel, **`git status` acusa o `VERSION` modificado** —
> ele é versionado e o bump o reescreve. Commitar o número é parte do deploy.

### Por que o hub não precisa do `usePwaUpdate`

O padrão de referência (Sul Alimentos) concilia a checagem de versão com o
service worker, porque lá o `reload()` seria servido pelo precache do próprio SW
e devolveria o `index.html` velho.

**Aqui não existe precache**: o `vite.config.ts` roda com
`strategies: 'injectManifest'` + `injectionPoint: undefined` justamente porque o
painel já ficou preso numa versão antiga por causa do Workbox (foi assim que
`/enrolar-2fa`, já no ar, caía no `<Route path="*">`). Sem precache, o
`window.location.reload()` busca o `index.html` do servidor de verdade — e o
`useVersionCheck` sozinho basta.

### Conferência

```bash
curl -s https://loginhub.astralwavelabel.com/api | jq '{version, buildDate}'
docker exec server_loginhub_frontend env | grep VITE_APP_
curl -s http://localhost:3006/src/features/version/VersionBadge.tsx | grep -o '"[0-9]\+\.[0-9]\+\.[0-9]\+"'
```

### Armadilhas

| Sintoma | Causa | Correção |
|---|---|---|
| Badge nunca muda de versão | o container da ui não foi recriado — o vite lê a env no start | `docker compose --env-file .env up -d` (recria) |
| Banner nunca aparece | health atrás de auth, ou 401 no fetch | o `app.get('/api')` tem que ficar **antes** do `app.use('/api', router)` |
| Banner nunca aparece, console mudo | CORS derrubou o preflight | não acrescente header custom ao `fetch` do `useVersionCheck` |
| Banner aparece sempre, em dev | `VITE_APP_VERSION` vazio comparado com a versão real | é o que a guarda `temBaseline` resolve — não a remova |
| Banner volta depois de cada reload | deploy parcial (api numa versão, ui em outra) | a marca em `sessionStorage` segura; conferir se os dois containers subiram |
| Deploy não muda nada | `up -d` sem o bump | usar `npm run docker:deploy` ou `./redeploy.sh` |
| Deploy pelo painel não acende o aviso | painel com a versão antiga do `redeploy.sh` genérico | o script que o painel executa vem da skill `[27]` no banco, não do disco — sincronizar com `awlskills edit 27 --file` |

---


## 🔧 Variáveis de Ambiente (`.env`)

O arquivo `.env` deve ser mantido na **raiz** do projeto.

> ℹ️ As `VITE_*` **não são mais build args**. Com o dev server, o Vite lê o `.env`
> da raiz em runtime (`envDir` do `vite.config.ts`) e também o `process.env` que
> vem do `env_file` do compose. Mudou uma `VITE_*`? Basta reiniciar o serviço
> (`docker compose --env-file .env restart login-hub-ui`) — sem rebuild.

```env
# ====================
# Servidor (API)
# ====================
PORT=3000
TZ=America/Sao_Paulo

# ====================
# Banco de Dados PostgreSQL
# ====================
DB_HOST=server_db_postgres
DB_PORT=5432
DB_NAME=login_hub
DB_USER=admin_root
DB_PASS='***'

# ====================
# Autenticação e Segurança
# ====================
JWT_SECRET='***'                # Chave privada para assinatura de JWT (login e magic links)
MASTER_API_KEY='***'            # Chave de administrador mestre para chamadas /admin/*
                                # NÃO crie VITE_MASTER_KEY: o prefixo VITE_ publica
                                # a variável no bundle e a chave vira pública.

# ====================
# 2FA (TOTP)
# ====================
# Chave de 32 bytes em HEX (64 chars). Gere com: openssl rand -hex 32
# Cifra o secret TOTP (AES-256-GCM) e é o pepper do HMAC dos códigos de
# recuperação. SEM ASPAS: hex não tem caractere especial, e o env_file
# entregaria as aspas como parte do valor.
# ⚠️ Trocar esta chave torna ilegíveis TODOS os secrets e backup codes gravados.
TWOFA_ENC_KEY=***

# ====================
# CORS
# ====================
# Origens permitidas ALÉM de *.astralwavelabel.com, separadas por vírgula.
# Aceita origem exata (https://app.exemplo.com) ou curinga (*.exemplo.com,
# que cobre o apex e os subdomínios). Só https.
# Um app cliente fora da nossa zona — app.sulalimentos.com, por exemplo —
# leva "blocked by CORS policy" no preflight do login sem estar declarado aqui.
CORS_EXTRA_ORIGINS=*.exemplo.com

# ====================
# URLs Públicas
# ====================
API_PUBLIC_URL=https://loginhub.astralwavelabel.com
UI_PUBLIC_URL=https://loginhub.astralwavelabel.com
VITE_API_URL=https://loginhub.astralwavelabel.com/api

# ====================
# Apps com provisionamento próprio (opcional)
# ====================
# Sobrescreve a URL base da API da Sul Alimentos usada pelo convite de vendedor
# (ver fluxo 5️⃣ e apps/ui/src/config/provisioning.ts). Sem esta linha vale o
# padrão de produção embutido no código.
# VITE_SUL_ALIMENTOS_API_URL=https://sul-api.astralwavelabel.com/api

# ====================
# Serviço de E-mail (SMTP Hostinger)
# ====================
SMTP_HOST=smtp.hostinger.com
SMTP_PORT=587
SMTP_USER=awlsrvlab@astralwavelabel.com
SMTP_PASS='***'

# ====================
# Remetente por aplicativo (opcional)
# ====================
# Por padrão todo e-mail sai de SMTP_USER. As chaves seguem `aplicativos.id`:
#   SMTP_APP_<id>_FROM / _USER / _PASS / _HOST / _PORT
# ⚠️ Sem _USER/_PASS próprios, o envio sai pela conta padrão só trocando o
# cabeçalho From — a maioria dos provedores recusa, e o SPF do outro domínio
# não cobre o nosso servidor. Crie a caixa de verdade.
#SMTP_APP_2_FROM=contato@sulalimentos.com
#SMTP_APP_2_USER=contato@sulalimentos.com
#SMTP_APP_2_PASS='***'

# ====================
# Versão do build (gerado — não editar à mão)
# ====================
# Escrito por scripts/bump-version.mjs a partir do arquivo VERSION. O compose
# entrega APP_VERSION para a api (health check) e a MESMA string como
# VITE_APP_VERSION para a ui (badge + aviso de nova versão).
APP_VERSION=1.0.1
APP_BUILD_DATE=2026-08-28T03:40:29.753Z
```

### Remetente por aplicativo

Um convite da Sul Alimentos saindo de `awlsrvlab@astralwavelabel.com` confunde
quem recebe: a pessoa foi convidada para um cliente e o e-mail chega de um
domínio que ela nunca viu. As chaves `SMTP_APP_<id>_*` resolvem isso.

| Config presente | O que acontece |
|---|---|
| `_USER` + `_PASS` | Transporte dedicado, autenticado na caixa do cliente. **É o único caminho que passa em SPF/DKIM do domínio dele.** |
| só `_FROM` | Reusa a conta padrão trocando o cabeçalho. A Hostinger tende a recusar remetente fora da conta autenticada; se passar, cai em spam. Serve para teste. |
| nada | Remetente padrão do hub. |

Valores de exemplo (`__DEFINIR__`, `***`, `changeme`) são tratados como ausentes
— um placeholder ligaria um SMTP que só sabe falhar, derrubando os convites
daquele app.

---

## 🛣️ Endpoints da API

**Base URL:**
- Pública: `https://loginhub.astralwavelabel.com/api`
- Interna Docker (`awl_network`): `http://server_loginhub_backend:3000/api`

---

### 🔓 Autenticação (`/auth`)

| Método | Path | Autenticação | Descrição |
|---|---|---|---|
| `POST` | `/auth/login` | Público | Autentica e emite JWT 24h. Aceita `email`, `password` e `app_id` (opcional). |
| `POST` | `/auth/refresh` | Bearer Token (válido ou grace 7d) | Renova o token JWT por mais 24h. |
| `POST` | `/auth/setup-password` | Público (via Magic Link Token) | Define a senha no 1º acesso ou reset (invalida o Magic Link). **Três desfechos**: `requires2FA` + `challengeToken` se a conta já tem 2FA ativo; `require2FASetup` + passe de 10 min se falta enrolar; sessão de 24h só quando não há pendência. |
| `POST` | `/auth/logout` | Público | Retorna orientação para o cliente limpar o storage local. |

#### 2FA (`/auth/2fa`)

| Método | Path | Autenticação | Descrição |
|---|---|---|---|
| `POST` | `/auth/2fa/verify` | `challengeToken` no corpo | Fecha o login com o código do autenticador. Devolve a sessão de 24h. |
| `POST` | `/auth/2fa/verify-backup` | `challengeToken` no corpo | Idem, com um código de recuperação (uso único). |
| `GET` | `/auth/2fa/status` | Sessão **ou** passe `2fa-setup` | Se o 2FA está ativo e quantos códigos de recuperação restam. |
| `POST` | `/auth/2fa/setup` | Sessão **ou** passe `2fa-setup` | Gera o secret e a URI `otpauth://`. Ainda não ativa nada. |
| `POST` | `/auth/2fa/verify-setup` | Sessão **ou** passe `2fa-setup` | Confirma a ativação com um código. Devolve os códigos de recuperação **uma única vez**, encerra as demais sessões e **devolve a sessão nova** — grave-a, senão a requisição seguinte cai em `SESSAO_REVOGADA`. |
| `POST` | `/auth/2fa/disable` | Sessão (só) | Desativa. Exige `codigo` (TOTP) **ou** `backupCode`. |
| `POST` | `/auth/2fa/backup-codes` | Bearer Token | Regenera os códigos (exige `codigo` TOTP). Invalida os anteriores. |
| `GET` | `/auth/2fa/backup-codes` | Bearer Token | Mesmo handler, código em `?code=`. Existe por compatibilidade — **prefira o POST**: na query string o código para em log de acesso e histórico do navegador. |

**Limites de tentativa** — em memória, por processo, por CONTA (não por IP: as APIs
dos tenants chegam todas pelo mesmo gateway da rede interna):

| Rotas | Limite | Chave |
|---|---|---|
| `/auth/login` | 10 por 15 min | e-mail normalizado |
| `verify`, `verify-backup` | 5 por 15 min | `sub` do `challengeToken` |
| `setup`, `verify-setup`, `disable`, `backup-codes`, `status` | 10 por 15 min | `sub` da sessão |

> A contrapartida de limitar por conta: quem souber o e-mail de alguém consegue
> queimar o balde daquela conta por 15 min. É o preço de não tratar todos os
> tenants como um cliente só — eles chegam pelo mesmo gateway interno.

Ao estourar: `429` com `Retry-After` em segundos. O contador zera a cada restart
da API — é aceitável para travar força bruta, mas não sobreviveria a réplicas.

---

### 🔐 Administração (`/admin/*`)

*Exige `x-api-key: <MASTER_API_KEY>` (chamador servidor-a-servidor) **ou**
`Authorization: Bearer <sessão master>` (o painel). Ver [Sessão master](#-sessão-master-e-a-master-key).*

#### Aplicativos (Tenants)

| Método | Path | Body / Params | Descrição |
|---|---|---|---|
| `GET` | `/admin/apps` | - | Lista todos os aplicativos com contagem de usuários (`total_usuarios`), `logo`, `bot_url` e `platform_url`. |
| `GET` | `/admin/apps/:id` | - | Obtém detalhes completos de um aplicativo. |
| `POST` | `/admin/apps` | `CreateAppDTO` | Cadastra novo aplicativo (+ conta admin inicial opcional). |
| `PUT` | `/admin/apps/:id` | `UpdateAppDTO` | Atualiza dados (`nome`, `email`, `documento`, `telefone`, `logo`, `bot_url`, `platform_url`, `categoria_id`). Trocar de categoria manda o app para o **fim** do novo grupo. |
| `PATCH` | `/admin/apps/:id/status` | `{ "status": "ativo" \| "inativo" }` | Altera a situação do aplicativo. |
| `PATCH` | `/admin/apps/:id/mover` | `{ "direcao": "cima" \| "baixo" }` | Sobe/desce o app **uma posição dentro da própria categoria** (renumera o grupo). Devolve `{ moveu: false }` quando já está na ponta. |
| `DELETE` | `/admin/apps/:id` | - | Exclui o aplicativo e remove em cascata todos os usuários vinculados. |

> A listagem de `GET /admin/apps` já vem na **ordem do painel**: categoria (pela
> `ordem` dela, "Sem categoria" por último), depois a `ordem` do app no grupo,
> depois o `id`. Cada item traz `categoria_id`, `categoria_nome` e `ordem`. O
> painel só agrupa — não reordena no cliente.

#### Categorias (grupos de apps do painel)

Criadas em 25/09/2026 (`db/005_categorias_ordem.sql`) para agrupar e ordenar os
apps no painel. Apagar uma categoria **não apaga app**: os apps dela voltam para
"Sem categoria", no fim, na ordem que tinham. Nome único sem distinção de caixa.

| Método | Path | Body / Params | Descrição |
|---|---|---|---|
| `GET` | `/admin/categorias` | - | Lista na ordem da tela, com `total_apps`. |
| `POST` | `/admin/categorias` | `{ "nome" }` | Cria no fim da lista. `409` se o nome já existe. |
| `PUT` | `/admin/categorias/:id` | `{ "nome" }` | Renomeia. |
| `PATCH` | `/admin/categorias/:id/mover` | `{ "direcao": "cima" \| "baixo" }` | Sobe/desce a categoria uma posição. |
| `DELETE` | `/admin/categorias/:id` | - | Remove; os apps voltam para "Sem categoria". |

#### Usuários

| Método | Path | Body / Params | Descrição |
|---|---|---|---|
| `GET` | `/admin/users` | - | Listagem global de usuários de todos os aplicativos. |
| `GET` | `/admin/apps/:id/users` | - | Lista usuários vinculados a um aplicativo específico. |
| `POST` | `/admin/users` | `CreateUserDTO` | Cria usuário. Gera Magic Link (1h); dispara e-mail com template se `emailHtml` for informado. |
| `PUT` | `/admin/users/:id` | `UpdateUserDTO` | Atualiza dados cadastrais, telefone, e-mail ou nível de acesso (`role`). |
| `PATCH` | `/admin/users/:id/status` | `{ "status": "ativo" \| "inativo" \| "bloqueado" }` | Atualiza o status do usuário. |
| `POST` | `/admin/users/:id/reset-password` | `{ "emailHtml"?: "..." }` | Invalida senha atual, gera Magic Link (1h) e dispara e-mail de redefinição. |
| `POST` | `/admin/users/:id/reset-2fa` | — | Descarta o autenticador da conta (perdeu o celular **e** os códigos). A exigência de 2FA **permanece**: a pessoa reenrola no próximo login. Encerra as sessões abertas. |
| `DELETE` | `/admin/users/:id` | - | Exclui a conta do usuário. |

---

#### Lista negra do login (28/10/2026)

| Método | Rota | Descrição |
|---|---|---|
| `GET` | `/admin/apps/:id/bloqueios` | Bloqueios do app: bloqueados, contagens abertas e liberados (30 dias) |
| `POST` | `/admin/bloqueios/:id/liberar` | Libera. Corpo `{ "por": "quem", "app_id": 2 }` — com `app_id`, só libera linha daquele app |
| `DELETE` | `/admin/bloqueios/:id?app_id=2&por=quem` | Apaga da lista uma linha **já liberada** (botão Excluir do painel, 05/11/2026); quem excluiu vai para o log da API (`[bloqueio] excluído …`). Bloqueio ativo não se apaga: 404 |

Quem está barrado recebe `423 { error: "ACESSO_BLOQUEADO" }` no `/auth/login` e no `/auth/2fa/verify*`.

No painel do hub a lista aparece na página de usuários de cada app (`BloqueiosPanel`): bloqueados com o botão Liberar, quem está errando sem ter travado e os liberados dos últimos 30 dias.

#### Celular + computador por CPF (05/11/2026)

Pedido do dono da Sul: a regra de 04/11 (abaixo) passa a ter **duas vagas por conta de CPF**, um **celular** e um **computador** (`db/008_aparelho_por_tipo.sql`, chave `(usuario_id, tipo)`).

- **Quem decide a vaga é o hub**, pelo navegador que fez o `POST /auth/login`: `Sec-CH-UA-Mobile` primeiro, depois o User-Agent (Android, iPhone, iPad, `SulRastreadorApp/` → celular; Windows, Mac, Linux, ChromeOS → computador; sem informação → celular). O nome que o app manda é só para leitura. A vaga viaja assinada no desafio do 2FA (`apt`).
- Outro aparelho **do mesmo tipo** → `409 APARELHO_EM_USO` com `tipo` e a mensagem "Este CPF já está conectado em outro celular/computador (…)".
- **PC compartilhado:** quando um login completa num aparelho, a vaga de qualquer OUTRA conta presa a esse mesmo aparelho é solta (registro `saiu`, "outro CPF entrou neste aparelho") — o app guarda uma sessão por navegador, a do anterior já foi substituída ali.
- **Computador parado há mais de 12 h** (`COMPUTADOR_EXPIRA_HORAS`): a vaga vale como livre e o próximo login de outro computador assume (registro `saiu` do anterior). Celular não expira.
- **Revogação por aparelho:** Sair, Liberar e PC compartilhado soltam só a vaga daquele aparelho. O `GET /auth/session-floor` responde "piso = agora" para o token cujo `apa` perdeu a vaga, e o `criarVerificadorDeRevogacao` do kit guarda o piso por **usuário + aparelho** — o outro aparelho não cai. O piso da conta inteira só é carimbado quando o Liberar deixa a conta sem vaga nenhuma.
- O `authMiddleware` do hub também recusa (`401 SESSAO_REVOGADA`) o token de CPF cujo `apa` perdeu a vaga.
- PC compartilhado só solta vaga do **mesmo app e mesma vaga** (o id do aparelho vem do cliente). Ao prender, a linha do mesmo aparelho na OUTRA vaga da própria conta sai. Sair na **última** vaga carimba o piso da conta (tokens sem `apa` da transição não voltam a renovar).
- Id do aparelho: 16 a 64 caracteres `[A-Za-z0-9_-]` (o app manda UUID). iPad: o Safari do iPadOS se anuncia como Mac; o nome mandado pelo app (`iPad · …`) só pode puxar para celular, nunca dar um computador.
- `POST /admin/aparelhos/:usuarioId/liberar` aceita `tipo` (`celular`/`computador`); sem ele, solta as duas. Com `so_vaga: true`, sai só o aparelho
  daquela vaga, sem levar os outros liberados do tipo. Remover um liberado leva junto a vaga antiga do mesmo aparelho (15/12/2026).
- `GET /admin/apps/:id/aparelhos`: cada preso traz `tipo` e `expirado`; cada evento do registro traz `tipo`.
- Painel: a ficha do funcionário mostra as duas vagas, cada uma com o próprio Liberar; a lista mostra 📱/💻.
- No Sistema Sul, o computador sai sozinho depois de 30 min parado (só conta de CPF; celular e Rastreador ficam de fora).

#### Um aparelho por conta de CPF (04/11/2026)

Pedido do dono da Sul Alimentos: conta de **CPF** (11 dígitos no lugar do e-mail) só fica logada em **um aparelho**, e todo login fica registrado com o **nome do aparelho e o IP** (`db/007_login_aparelhos.sql`, `packages/services/src/AparelhoService.ts`).

| Método | Rota | Descrição |
|---|---|---|
| `GET` | `/admin/apps/:id/aparelhos` | `{ presos, registro }`: quem está preso a qual aparelho (nome, IP, desde, último acesso) e os últimos 200 eventos; com `?usuario=ID`, só os dessa pessoa (ficha de acesso) |
| `POST` | `/admin/aparelhos/:usuarioId/liberar` | Solta a conta do aparelho. Corpo `{ "por": "quem", "app_id": 2 }` — com `app_id`, só solta conta daquele app |

- O app manda no `POST /auth/login` os campos `aparelho_id` (id aleatório guardado no navegador, `[A-Za-z0-9_-]{8,64}`) e `aparelho_nome` (ex.: `Android · SM-A146M · Chrome`). No `auth-kit` é a opção `aparelho` do `createHubAuth`.
- **Prende só no login completo** (depois do 2FA): o aparelho viaja assinado no `challengeToken` (`apa`/`apn`) e o `verify` prende. Prender na senha deixaria quem sabe só o CPF tomar o lugar do dono.
- Outro aparelho: `409 { error: "APARELHO_EM_USO", aparelhoNome, message }` já na senha (e de novo no `verify`, se outro concluiu no meio). Conta de CPF sem `aparelho_id` (app antigo): `409 APARELHO_DESCONHECIDO`. Recusa não soma na lista negra (a senha estava certa).
- A sessão de CPF leva a claim `apa`; o `/auth/refresh` só renova se `apa` ainda for o aparelho preso — liberado ou solto por logout → `SESSAO_REVOGADA`.
- **Solta** no `POST /auth/logout` com o token do aparelho preso (o kit avisa no `logout()`), ou pelo `liberar` do app (na Sul: tela Lista negra → Aparelhos).
- Tabelas: `usuarios_aparelho` (uma linha por usuário: `aparelho_id`, `aparelho_nome`, `ip`, `desde`, `ultimo_acesso`) e `login_aparelhos` (registro: `entrou`, `recusado`, `saiu`, `liberado`, com nome, IP e detalhe). O IP é o `ipDoCliente` e fica só no registro: celular troca de IP a toda hora, a regra é pelo id.
- Sessão **sem** `apa` (emitida antes desta regra, ou pela conclusão do enrolamento/reset) renova enquanto nenhum aparelho estiver preso à conta; quando um aparelho prende, ela para de renovar — ninguém cai no dia da mudança.
- **Soltar derruba:** logout no aparelho preso e Liberar carimbam o piso de sessão (`usuarios_2fa.sessoes_validas_desde`): o aparelho velho cai no próximo request/refresh (apps com `/auth/session-floor`: até 60 s).
- `liberar` exige `app_id` (400 sem ele). A recusa por corrida sai do próprio `INSERT … ON CONFLICT … RETURNING` (sem janela entre gravar e conferir).
- `emitirSessaoDelegada` (bot, 600 s, chave própria) não passa pela regra e não leva `apa`: para conta de CPF presa o bot ainda abre sessão curta; o refresh dela cai em `SESSAO_REVOGADA`.
- **Transição datada:** o ramo "token sem `apa` renova enquanto ninguém estiver preso" existe só para não derrubar quem estava logado em 04/11/2026. Quando todas as contas de CPF tiverem aparelho preso, tirar o ramo (`if (!apa) return !p` → `return false`).
- **Retenção (LGPD):** a coluna `conta` do registro só é preenchida sem usuário conhecido (senão vem de `usuarios`); `login_aparelhos` guarda 6 meses; o expurgo roda junto com as gravações (no máximo 1x/hora).

#### Aparelho registrado: CPF + CPF sem o código (24/11/2026, `db/021_aparelho_confiavel.sql`)

Pedido do dono da Sul Alimentos: "o LoginHUB dos membros da Sul deve logar CPF + CPF e já ter o 2FA da conta cadastrado com o ícone da Sul, sem precisar pôr a palavra-passe"; "precisamos registrar todos os dispositivos do usuário"; "o admin pode visualizar todos os aparelhos de cada usuário". Vale só em app com **`aplicativos.aparelho_confiavel = TRUE`** (hoje só o app 2, Sul Alimentos) e só para conta de CPF.

- **O 2FA passa a valer uma vez por aparelho.** O primeiro login de um aparelho é o de sempre (CPF + CPF + Google Authenticator). Ao concluir, o `verify` prende a vaga **e** sorteia a **chave do aparelho** (32 bytes, base64url), que sai uma vez na resposta (`aparelho_confianca`) e fica no navegador; no banco, só o sha256 (`usuarios_aparelho.confianca_hash`).
- Nos logins seguintes o app manda `aparelho_confianca` no `POST /auth/login`. Senha certa + conta com 2FA ativo + o MESMO aparelho ocupando a vaga + a chave conferindo (`timingSafeEqual`) → sessão direto, sem desafio. Faltou qualquer coisa → desafio de sempre. O id do aparelho sozinho não basta: ele viaja em todo login e fica no registro.
- **A confiança sai junto com a vaga:** Liberar, logout no aparelho, outro aparelho tomando a vaga (computador/cofre parados 12 h) ou outro CPF no mesmo computador apagam a linha ou zeram o hash (o `ON CONFLICT` do `prender` só guarda o hash quando o aparelho é o mesmo). **Resetar 2FA** zera o hash de todos os aparelhos da conta: o autenticador novo vale uma vez em cada aparelho de novo. A vaga do **Telegram** nunca é confiável (troca de dono sem 2FA).
- Senha errada continua somando na lista negra; chave errada não soma (só volta a pedir o código).
- `GET /admin/apps/:id/aparelhos` diz, em cada vaga, `confiavel: true|false` (o hash nunca sai). Na Sul: tela Lista negra → Aparelhos, agrupada por pessoa.
- **Conta do app no "Meu cofre":** `GET /cofre/conta-do-app` (atrás do `cofreAuth`, só sessão do usuário — nunca master nem máquina do CLI) devolve `{ conta: { titulo, usuario, url, logo, totp } }` da **própria** conta, montada na hora pelo `TwoFactorService.contaDoApp` (o hub decifra o secret do 2FA, como faz para conferir o código). A tela mostra o cartão `ContaDoAppCartao` no topo do Meu cofre — logo do app, CPF e o código ao vivo — sem palavra-passe. Nada é gravado no cofre, então um "Resetar 2FA" já aparece no cartão. O cofre pessoal (com palavra-passe) continua embaixo, opcional. Fora de app com a opção: `{ conta: null }`.
- Teste: `npx tsx scripts/teste-aparelho-confiavel.ts` (API no ar, conta de CPF de teste criada e apagada pelo próprio teste; 16 casos).
- **Ficha de acesso no painel** (v1.1.8; desde a v1.1.9 é o único lugar, o painel "Aparelhos conectados" saiu): tocar no nome do usuário (em Usuários do app) abre onde ele está autenticado — o aparelho preso com IP, desde e último acesso, e o **Liberar** — ou, sem aparelho preso, o último login; embaixo, o histórico de logins dele (entrou/recusado/saiu/liberado). A lista mostra a mesma linha em todo usuário (verde = conectado, cinza = último login).
- Contas de e-mail não são presas, mas desde a v1.1.8 o login completo delas também entra no registro (`entrou`, detalhe "conta de e-mail (não fica presa)"), para o painel mostrar onde todo membro está autenticado. O id é do **navegador**, não do hardware: limpar os dados do site, outro navegador, ou o iPhone com o Safari e o app da tela de início (armazenamentos separados) contam como outro aparelho.

### 🫆 Login por biometria (`/auth/passkey/*`) — desde 10/11/2026

Passkeys / WebAuthn (`db/010_passkeys.sql`, `packages/services/src/PasskeyService.ts`, biblioteca
`@simplewebauthn/server`). A passkey com verificação do usuário (digital, rosto ou PIN do aparelho) **substitui senha +
código do autenticador** e devolve a mesma sessão do login completo. Ligada por app em `aplicativos.webauthn_rp_id`
(hoje só o MoneyAPP, `money.astralwavelabel.com`); a origem aceita é a da `platform_url`.

| Rota | Quem | O que faz |
|---|---|---|
| `GET /auth/passkey/disponivel?app_id=` | público | O app tem biometria ligada? |
| `POST /auth/passkey/login/opcoes` | público, 30 por 5 min por IP | Desafio de uso único (passe assinado de 5 min) |
| `POST /auth/passkey/login/verificar` | público | Confere a assinatura e devolve a sessão |
| `POST /auth/passkey/registro/opcoes` e `/registro/verificar` | **sessão completa** | Cadastra a biometria do aparelho |
| `GET /auth/passkey`, `DELETE /auth/passkey/:id` | sessão completa | Lista e remove os aparelhos da própria conta |

- Só cadastra quem já entrou com senha + 2FA. O desafio vale uma vez (o `jti` do passe é queimado).
- Conta de CPF (Sul Alimentos): só pelo link Vincular dispositivo (seção abaixo, fase F3, 10/12/2026).
- `POST /admin/users/:id/reset-2fa` revoga também todas as passkeys da conta (perdeu o celular).
- Cliente dos apps: `packages/auth-kit/src/hubPasskeyClient.ts`, sem dependência; o `sync-auth-kit.sh` leva só para
  o app que tem `webauthn_rp_id`.
- A API roda com `NODE_ENV=production`: **nunca** rode `npm install` dentro do container dela (tira as dependências
  de desenvolvimento e o `ts-node-dev` some). Dependência nova entra pela imagem: `docker compose build
  login-hub-api` e `up -d -V --force-recreate --no-deps login-hub-api`.

Documento: "Projeto - LoginHUB ／ Plano Biometria (passkeys)", pasta 📦 Documentação do servidor do Drive.

### 🔗 Vincular dispositivo e aprovação por QR (`/auth/vinculo/*`, `/auth/qr/*`) — desde 10/12/2026

O "iToken" da Sul Alimentos (pedido do dono: "algo próximo ao iToken do Itaú, porém com o convite saindo do
LoginHUB"). Na conta de CPF, o **celular vinculado** substitui o Google Authenticator. É a fase F3 do plano da
biometria, feita com a mesma passkey da seção acima, presa a uma vaga de aparelho. Arquivos: `db/030_vinculo_biometria.sql`,
`packages/services/src/VinculoService.ts`, `apps/api/src/controllers/vinculos.ts`; botão na ficha do usuário
(`AcessoUsuarioSheet.vue`).

1. **Convite**: na ficha da conta (Segurança, toque no nome), o admin toca em **Vincular dispositivo** (motorista:
   também *Vincular segundo celular*). Sai um link `https://<app>/ativar?c=<token>`, de uso único e válido por 24 h. O
   link aparece uma vez só; no banco fica só o sha256. Gerar outro cancela o anterior.
2. **Ativação**: a pessoa abre o link no celular e digita o CPF, que tem de ser o da conta (5 erros queimam o link).
   Depois cadastra a biometria: passkey `platform` com verificação obrigatória e rpId do app. O aparelho fica com a
   vaga `celular` (ou `celular2`), e a passkey anterior dessa vaga é revogada.
3. **Daí em diante**, para a conta com aparelho vinculado:
   - **celular**: entra só pela biometria (`/auth/passkey/login/*`). A sessão sai presa ao aparelho da passkey
     (`apa`). Senha no celular → `403 USE_BIOMETRIA`;
   - **computador e Telegram**: CPF + senha devolvem `requires2FA` com `methods: ['qr']` e `qr: { url, numero }`. O
     computador mostra o QR e o número. O celular abre `https://<app>/aprovar?q=<id>`, escolhe o número certo entre
     três e confirma com a biometria. O computador pergunta em `POST /auth/qr/estado` (202 enquanto espera) até
     virar sessão. O computador aprovado vira aparelho confiável (db/021) e não pede QR de novo enquanto tiver a vaga;
   - **cofre do hub**: recusado (`USE_BIOMETRIA`). Ele servia para ler o código do autenticador.
4. **Virada** (`aplicativos.biometria_obrigatoria = TRUE`): vale para toda conta de CPF do app. Quem não vinculou
   recebe `403 SEM_VINCULO` até ativar o link. Antes da virada, só quem já vinculou segue o fluxo novo.

| Rota | Quem | O que faz |
|---|---|---|
| `GET /admin/users/:id/vinculo` | admin (escopo do usuário) | Convite aberto e aparelhos vinculados |
| `POST /admin/users/:id/vinculo` `{ vaga? }` | admin | Gera o link (sai uma vez) |
| `DELETE /admin/users/:id/vinculo/convite` | admin | Cancela o link aberto |
| `DELETE /admin/users/:id/vinculo?vaga=` | admin | Tira o celular vinculado (passkey e vaga) |
| `POST /auth/vinculo/descrever` `{ c }` | público | App, primeiro nome e validade do link |
| `POST /auth/vinculo/opcoes` `{ c, login, aparelho_id, aparelho_nome }` | público, limite da biometria | Confere o CPF e devolve as opções do cadastro |
| `POST /auth/vinculo/concluir` `{ challengeToken, resposta }` | público | Vincula e devolve a sessão (+ `aparelho_id`) |
| `POST /auth/qr/descrever` `{ q }` | público | Pedido do computador e três números |
| `POST /auth/qr/opcoes` / `aprovar` / `recusar` | público | Biometria de aparelho vinculado + número certo aprovam; "Não fui eu" recusa |
| `POST /auth/qr/estado` `{ challengeToken }` | computador, 600 por 15 min por IP | 202 pendente, 200 sessão, 403 recusado |

- **Liberar** o celular no painel (ou *Tirar*) revoga também a biometria daquela vaga: o aparelho antigo não entra mais.
- O *Resetar 2FA* revoga todas as passkeys da conta, inclusive a vinculada.
- Número errado na aprovação recusa o pedido e fica no registro de aparelhos.

### 🖼️ Foto da conta (a do cadastro do app) — desde 12/12/2026

Pedido do dono da Sul Alimentos: "no LoginHUB precisa ter a opção de adicionar a foto igual o RH tem, para manter o
padrão entre os apps"; escolha dele: **uma foto só**. O hub **não guarda foto**: em app configurado em
`LOGIN_FOTOS_URLS` (hoje `2=https://api.sulalimentos.com/api/rh-hub`, chave `LOGIN_BLOQUEIO_WEBHOOK_KEY`), a lista de
usuários mostra a foto do RH do app e a ficha (⋯) ganha **Foto** com **Adicionar/Trocar foto** e **Remover**, ligada
pelo login de CPF. Trocar no hub grava no RH; trocar no RH aparece no hub (cache de 1 min).
Arquivos: `packages/services/src/FotoService.ts`, `GET /admin/apps/:id/fotos` e
`PUT /admin/apps/:id/usuarios/:usuarioId/foto` (`VinculoController`), `apps/ui/src/components/users/FotoDaConta.vue`
(recorta em quadrado de 160 px WebP no navegador, como o AvatarPicker do RH). Conta de e-mail ou CPF sem ficha no RH
não tem foto (404 `SEM_FICHA_NO_APP`).

### 📱 Liberação de aparelho pelo admin (`/admin/.../liberacoes`) — desde 12/12/2026

Pedido do dono da Sul Alimentos: "depois de digitar CPF + CPF ele deve enviar o pedido de liberar pelo LoginHUB da Sul
Alimentos e, se já tiver liberado, não deve pedir novamente"; revisão do mesmo dia: "somente via CPF + CPF + liberação
no LoginHUB; eu posso liberar quantos dispositivos quiser; deve ficar registrado no LoginHUB". Vale só em app com
**`aplicativos.liberacao_aparelho = TRUE`** (hoje só o app 2, Sul Alimentos), só para conta de CPF, no **celular e no
computador** e, desde a db/033, no Telegram (o cofre do hub segue nas vagas). Arquivos: `db/031_liberacao_aparelho.sql`,
`db/032_aparelhos_liberados.sql`, `packages/services/src/LiberacaoService.ts`, painel
`apps/ui/src/components/seguranca/LiberacoesPanel.vue` (Usuários do app) e a seção **Aparelhos liberados** da ficha.

1. CPF + senha num aparelho **não liberado** → `requires2FA` com `methods: ['liberacao']` e `liberacao: { id, expiresIn }`,
   sem código e **sem vaga** (não há `APARELHO_EM_USO`). O hub grava o pedido (`liberacoes_aparelho`, 24 h) e avisa o app
   por webhook (`LOGIN_LIBERACAO_WEBHOOKS="2=https://api.sulalimentos.com/api/seguranca/aviso-liberacao"`, chave
   `LOGIN_BLOQUEIO_WEBHOOK_KEY` em `x-api-key`); a Sul manda o aviso no Telegram com o link do painel.
2. O aparelho pergunta em `POST /auth/qr/estado` (o mesmo do QR): 202 enquanto espera. O passe vive 30 min; vencido
   (401), o app refaz CPF + senha e cai no **mesmo** pedido (um pedido aberto por aparelho).
3. Um admin do app (ou o master) toca em **Liberar** ou **Recusar**. Liberado, o próximo `qr/estado` devolve a sessão e a
   chave do aparelho (`aparelho_confianca`), uma vez só, e o aparelho ganha uma linha em **`aparelhos_liberados`** (só o
   sha256 da chave). Recusado → 403 `LIBERACAO_RECUSADA`; o próximo login abre outro pedido.
4. Daí em diante o aparelho entra com CPF + CPF. **Quantos aparelhos o admin quiser** por conta, todos ao mesmo tempo.
   Pedido liberado que o aparelho não chegou a usar (fechou a tela) entra direto no próximo CPF + CPF dele.

- A sessão sai presa ao aparelho (`apa`); `sessaoValida` (refresh) e `vinculoExiste` (session-floor) aceitam aparelho
  liberado e não removido. **Logout não remove** o aparelho da lista.
- **Remover**: na ficha (Aparelhos liberados) ou pela tela do app — `POST /admin/aparelhos/:usuarioId/liberar` com
  `liberado_id` tira só aquele; com `tipo`, os daquele tipo. A sessão dele cai em até 1 minuto (session-floor).
- `GET /admin/apps/:id/aparelhos` devolve os liberados junto com as vagas em `presos`, com `liberadoId` e `liberadoPor`.
- Os aparelhos que já eram registrados (db/021) entraram como liberados na migração 032: não pedem de novo.
- Até 5 pedidos abertos por conta (`429 LIBERACAO_LIMITE`); senha errada não abre pedido e soma na lista negra como sempre.
- Teste: `npx tsx scripts/teste-liberacao-aparelho.ts` (API no ar; conta de CPF de teste criada e apagada pelo próprio teste).

**Biometria do celular, app do computador e Telegram** (db/033, 15/12/2026; pedido do dono: "depois de autenticado, o
dispositivo do celular deve logar com biometria, o do PC somente pelo executável, removendo completamente o 2FA do Google"):

- **Celular**: a primeira sessão do aparelho liberado traz `aparelho_biometria: 'cadastrar'`. Com ela o app cria a passkey
  (`/auth/aparelho/biometria/opcoes` → `/concluir`), presa àquele aparelho. Daí em diante CPF + senha naquele celular
  respondem 403 `USE_BIOMETRIA`, e a entrada é por `/auth/passkey/login/*` mandando `aparelho_id`, `aparelho_nome` e
  `aparelho_confianca`: biometria boa em aparelho não liberado = 403 `APARELHO_NAO_LIBERADO`. Perdeu a biometria:
  `refazer_biometria: true` no login abre pedido novo, e a liberação derruba a passkey antiga. Remover o aparelho também.
- **Computador**: com `aplicativos.computador_so_app = TRUE`, só entra o login que traz `aparelho_app: 'desktop'` (o
  executável); navegador = 403 `USE_O_APP_DO_COMPUTADOR`. É o próprio app que se declara: a trava de verdade continua
  sendo a liberação do admin. Vale no login; sessão aberta antes segue até acabar. `GET /auth/passkey/disponivel` devolve
  `computador_so_app` para a tela já abrir com o instalador.
- **Telegram** também é liberado pelo admin, sem código. O app decide por fora do painel com as mesmas rotas
  `liberar`/`recusar` (credencial master), mandando `por` com o nome de quem tocou no botão do bot.
- `authMiddleware` aceita a sessão de aparelho liberado (antes só olhava as vagas e respondia `SESSAO_REVOGADA`).
- Teste: `npx tsx scripts/teste-biometria-app-telegram.ts` (autenticador de software; contas de teste próprias).

| Rota | Quem | O que faz |
|---|---|---|
| `GET /admin/apps/:id/liberacoes[?usuario=]` | admin (escopo do app) | Pedidos abertos primeiro, depois os decididos (100 últimos) |
| `POST /admin/liberacoes/:lid/liberar` `{ app_id }` | admin | Libera o aparelho (pedido aberto e do app) |
| `POST /admin/liberacoes/:lid/recusar` `{ app_id }` | admin | Recusa o pedido |
| `POST /admin/liberacoes/:lid/remover` `{ app_id }` | admin | Aparelho já liberado deixa de entrar (botão Remover dos Decididos): cancela a liberação sem uso, tira da lista, derruba a sessão e a biometria; o aparelho sai da lista |
| `POST /auth/aparelho/biometria/opcoes` e `/concluir` | sessão de celular liberado | Cadastra a biometria daquele aparelho |

### 🎫 Código de artista (`/auth/codigo-artista`) — desde 16/12/2026

Pedido do dono da Astral Wave: "o artista será logado com o seu código de artista único, enviado por e-mail; daí vem o
pedido de liberação pro LoginHUB; mostre o código de cada artista no hub". Vale só em app com **`aplicativos.login_por_codigo = TRUE`**
(hoje o app 8, Astral Wave; liga junto com `liberacao_aparelho`). É a Sul (CPF + CPF + liberação, db/031-033) com o código no lugar do
CPF: o código só **identifica a conta**, quem abre a sessão é a liberação do aparelho pelo admin. Arquivos: `db/034_codigo_artista.sql`,
`packages/services/src/CodigoArtistaService.ts`, `AuthService.loginPorCodigoArtista`, `scripts/teste-codigo-artista.ts`.

- **Código**: `AW-XXXX-XXXX-XXXX`, 12 caracteres Crockford (sem I, L, O, U) do CSPRNG (60 bits). Tabela `codigos_acesso`: o HMAC
  (`codigo_hash`) acha a conta; o texto vai **cifrado** (AES-256-GCM, chave derivada do `JWT_SECRET`) para o admin **ver** na ficha e na lista
  do app (pedido do dono) e reenviar. Um código ativo por usuário; gerar outro revoga o antigo. O 1º uso vale 7 dias (`CODIGO_ARTISTA_DIAS`);
  depois de usado não vence (o aparelho liberado é quem manda).
- **Convite**: `POST /admin/users` num app com a opção gera o código e o envia por e-mail (o `emailHtml` do app traz `__CODIGO__`, como
  traz `__MAGIC_LINK__`); não há link de senha e o código **não volta** na resposta. Sem `emailHtml`, vale o modelo do hub.
- **Login**: `POST /auth/codigo-artista` `{ codigo, app_id, aparelho_id, aparelho_nome, aparelho_app? }` → o mesmo `requires2FA` + `liberacao`
  da Sul (aparelho novo), perguntado em `/auth/qr/estado`; aparelho liberado com a chave entra direto. Código errado/revogado/vencido: 401
  `CODIGO_INVALIDO` (soma na lista negra); limite de 30 por IP real em 15 min (`rateLimitCodigoArtista`).
- **Sessão presa ao aparelho** (`apa`) vale também para conta de e-mail: `sessaoValida`, o session-floor e o `authMiddleware` conferem o
  aparelho; remover o liberado derruba a sessão dele em até 1 minuto.
- **Admin** (`orgRouter`): `GET /admin/apps/:id/codigos`, `GET|POST|DELETE /admin/users/:id/codigo`, `POST /admin/users/:id/codigo/enviar`.
  UI: coluna "Código de artista" na lista de usuários do app e seção na ficha (copiar, enviar por e-mail, gerar novo, revogar).
- **Aviso**: `LOGIN_LIBERACAO_WEBHOOKS="2=…;8=https://astralwavelabel.com/api/hub/aviso-liberacao"` (mesma chave `LOGIN_BLOQUEIO_WEBHOOK_KEY`);
  a API da label avisa os admins no @astralwavelabel_bot.
- **Só o código (17/12/2026, pedido do dono)**: em app com `login_por_codigo` o hub recusa `/auth/login` (403 `USE_O_CODIGO`), o código de e-mail (nem envia), o link de
  senha e o login por assinatura do cofre; sessão antiga sem aparelho cai no refresh e no session-floor. Só vale a sessão aberta pelo código (presa a aparelho
  liberado) e a master. Admins da label também entram pelo código.
- **Não há biometria no artista ainda**: passkey exige `webauthn_rp_id` do app 8 (hoje só MoneyAPP); celular liberado entra só com o código.
- Troca do código **não derruba** as sessões abertas (só a remoção do aparelho derruba); código vazado = trocar e remover os aparelhos suspeitos.
- Teste: `npx tsx scripts/teste-codigo-artista.ts` (API no ar; conta de teste própria; liga e restaura as opções do app 8).

### 💳 Venda por assinatura (`/venda/*` e `/admin/.../vendas`) — desde 10/11/2026

O hub vende app por **assinatura mensal** (hoje o MoneyAPP, app 3): cartão automático no Mercado Pago, na conta
da Astral Wave (`MP_ACCESS_TOKEN` no `.env`, a mesma da loja de tracks). Tabelas em `db/009_assinaturas_afiliados.sql`
(`planos_app`, `afiliados`, `assinaturas`, `assinatura_pagamentos`); código em `packages/services/src/AssinaturaService.ts`.

| Rota | Quem | O que faz |
|---|---|---|
| `GET /venda/apps/:appId/plano?ref=` | público | Preço do plano (e o nome do afiliado do `ref`) |
| `POST /venda/apps/:appId/assinar` | público, 8 por 15 min por IP | Grava a assinatura `iniciada`, cria a assinatura pendente no Mercado Pago e devolve a página do cartão |
| `POST /venda/apps/:appId/afiliados` | público, mesmo limite do checkout | Botão "link de afiliado" da página de venda: nome completo, WhatsApp, CPF e e-mail; cria o afiliado (`origem = 'pagina'`, `db/011`), manda o link por e-mail e devolve o link. Mesmo e-mail de novo devolve o link que já existia |
| `GET /venda/assinaturas/:ref` | público | Estado do pedido; confere no Mercado Pago se ainda está `iniciada` |
| `ALL /venda/webhook-mp` | Mercado Pago | Aviso; só dispara a conferência (o estado vem de consultar a API de lá) |
| `GET /admin/apps/:id/vendas` | master | Plano, resumo, afiliados e assinantes |
| `PUT /admin/apps/:id/plano` | master | Preço, comissão padrão, à venda ou não |
| `POST /admin/apps/:id/afiliados`, `PUT`/`DELETE /admin/afiliados/:id` | master | Afiliados (o código vira `/assine?ref=<código>`) |
| `POST /admin/afiliados/:id/pagar-comissoes` | master | Marca como paga a comissão em aberto |
| `POST /admin/assinaturas/:id/cancelar`, `/reenviar-acesso`, `POST /admin/assinaturas/conferir` | master | Cancela no Mercado Pago, reenvia o e-mail de acesso, confere tudo agora |

- Cartão autorizado → a conta nasce (`addUser`, nível `user`) e sai o e-mail `templates/assinaturaEmail.ts` (link
  da senha, onde instalar o PWA, bot do Telegram). Pausada ou cancelada → `usuarios.status = 'inativo'`.
- Cada mensalidade aprovada vira uma linha em `assinatura_pagamentos`, com a comissão do afiliado gravada na
  porcentagem do dia. O preço novo vale para assinatura nova.
- A cada 30 minutos a API confere as assinaturas no Mercado Pago (`iniciarConferenciaDeAssinaturas`), então um
  aviso perdido se resolve sozinho.
- Tela: `apps/ui/src/pages/AppVendasPage.vue` (`/apps/:id/vendas`).

Documento: "Projeto - LoginHUB ／ Venda por assinatura e afiliados", pasta 📦 Documentação do servidor do Drive.

---

## 🔄 Fluxos de Autenticação e Regras de Negócio

### 1️⃣ Fluxo de Login e Desambiguação Multi-Tenant

Como um mesmo e-mail pode pertencer a múltiplos aplicativos clientes, o backend trata a autenticação da seguinte forma:

```
[ POST /api/auth/login ] { email, password, app_id? }
          │
          ├─► Se app_id foi informado ──► Autentica diretamente naquele app.
          │
          └─► Se app_id NÃO foi informado:
                │
                ├─► Valida as senhas dos apps vinculados ao e-mail.
                │
                ├─► Apenas 1 app teve senha correspondente ──► Sucesso (Login automático).
                │
                └─► 2 ou mais apps possuem a mesma senha ──► Retorna 409 AMBIGUOUS_EMAIL:
                      {
                        "error": "AMBIGUOUS_EMAIL",
                        "message": "Este e-mail está vinculado a mais de um aplicativo...",
                        "availableApps": [
                          { "id": "1", "nome": "MoneyAPP", "logo": "data:image/..." },
                          { "id": "2", "nome": "LifeDash", "logo": "data:image/..." }
                        ]
                      }
```

O app cliente exibe a interface de seleção e reenvia a requisição com o `app_id` selecionado.

---

### 2️⃣ Fluxo de Primeiro Acesso via Magic Link

O LoginHUB não gera senhas temporárias. Toda a inclusão de novos usuários utiliza **Magic Link**:

```
 ┌─────────────────────────────────────────────────────────────────────────┐
 │ 1. Admin cria usuário no LoginHUB UI (POST /admin/users)                │
 │    - Backend grava um hash placeholder (CSPRNG) como senha inicial.     │
 │    - Backend assina JWT (24h, `action: 'setup-password'`, claim `pwf`). │
 │    - SMTP envia o e-mail contendo o Magic Link ao usuário.              │
 └────────────────────────────────────┬────────────────────────────────────┘
                                      │
                                      ▼
 ┌─────────────────────────────────────────────────────────────────────────┐
 │ 2. Usuário clica no link do e-mail (redireciona para /setup-password)   │
 └────────────────────────────────────┬────────────────────────────────────┘
                                      │
                                      ▼
 ┌─────────────────────────────────────────────────────────────────────────┐
 │ 3. UI chama POST /auth/setup-password { token, novaSenha }              │
 │    - Backend valida o JWT e a `action`.                                 │
 │    - Confere o claim `pwf` contra o `senha_hash` atual (uso único).     │
 │    - Grava o hash da nova senha — o que mata o próprio link.            │
 └────────────────────────────────────┬────────────────────────────────────┘
                                      │
                                      ▼
 ┌─────────────────────────────────────────────────────────────────────────┐
 │ 4. Usuário é redirecionado para o Login e acessa o app com a nova senha│
 └─────────────────────────────────────────────────────────────────────────┘
```

> ℹ️ **Fallback de E-mail**: Se o SMTP falhar ao enviar o e-mail, a API retorna `{ emailSent: false, magicLinkToken: "..." }`. A UI exibe o link gerado para que o administrador possa enviá-lo manualmente ao usuário.

> 🔐 **Uso único sem coluna de controle**: o token carrega em `pwf` uma impressão
> digital (SHA-256, 16 hex) do `senha_hash` vigente na emissão. Definida a senha,
> o hash muda, a impressão deixa de bater e o link morre — sem estado no banco.
> Isso substituiu a flag `senha_padrao`, que era do *usuário* e não do *token*:
> dois links abertos dividiam o mesmo estado e um reset ressuscitava um convite
> anterior ainda não expirado. Token sem `pwf` é recusado (fail closed).

---

### 3️⃣ Fluxo de Redefinição de Senha (Reset)

1. O administrador aciona **"Resetar Senha"** no painel de usuários (`POST /admin/users/:id/reset-password`).
2. O backend substitui a senha por um valor aleatório do CSPRNG (ninguém o conhece) e gera um novo Magic Link token (expiração 24h), já com o `pwf` do novo hash — o que invalida qualquer link emitido antes.
3. O e-mail de redefinição é disparado. Ao acessar o link, o usuário define sua nova senha e conclui o processo.

---

### 4️⃣ Fluxo de Renovação de Sessão (Sliding Refresh)

```http
POST /api/auth/refresh
Authorization: Bearer <token-jwt>
```

- Valida o token atual (aceita tokens expirados há **até 7 dias** — Grace Period).
- **Aparelho liberado não vence por tempo** (21/12/2026, pedido do dono: "depois de logado um usuário não deve ser
  deslogado"): sessão com a claim `apa` de um aparelho em `aparelhos_liberados` (db/032, hoje só a Sul) renova mesmo
  depois dos 7 dias, enquanto o aparelho não for removido. Piso de sessão, conta/app bloqueados, Sair e Remover
  continuam encerrando. O auth-kit (`refresh`) passou a rejeitar com `HubApiError` 0/5xx quando falta rede ou o hub
  está fora (o app mantém a sessão) e a devolver `null` só na recusa de verdade.
- **Recusa qualquer token com a claim `action`** — magic link (`setup-password`),
  desafio de 2FA (`2fa-challenge`) e passe de enrolamento (`2fa-setup`) são
  passes de etapa única. Trocá-los por sessão aqui anularia a etapa que eles
  guardam (no caso do desafio, seria bypass do segundo fator).
- Respeita o **piso de sessão** (`sessoes_validas_desde`): token emitido antes da
  ativação do 2FA não se renova — devolve `SESSAO_REVOGADA`.
- Checa se o usuário e o aplicativo continuam com status `ativo` no banco de dados.
- Emite um novo token JWT com validade renovada de 24 horas.

---

### 5️⃣ Fluxo de Convite com Provisionamento no App

O fluxo padrão (2️⃣) resolve tudo dentro do LoginHUB. Alguns apps, porém, guardam
dados do usuário que o hub não conhece — CPF, comissão, contrato. Convidar só
pelo hub deixaria a pessoa com **login válido e sem cadastro no app**.

Para esses apps o fluxo **inverte**: o modal de convite chama o endpoint do
próprio app, e é ele quem cria o usuário no LoginHUB (via M2M) e a linha na base
dele — numa operação só, sem meio-caminho.

```
 ┌─────────────────────────────────────────────────────────────────────────┐
 │ 1. Admin abre "Convidar Usuário" num app provisionado                   │
 │    - A UI consulta config/provisioning.ts pelo app_id.                   │
 │    - O modal ganha o papel do app ("Vendedor") + os campos extras.       │
 └────────────────────────────────────┬────────────────────────────────────┘
                                      │
                                      ▼
 ┌─────────────────────────────────────────────────────────────────────────┐
 │ 2. UI faz POST direto no endpoint do APP (não no LoginHUB)              │
 │    - Ex: POST https://sul-api.../api/vendedor                            │
 └────────────────────────────────────┬────────────────────────────────────┘
                                      │
                                      ▼
 ┌─────────────────────────────────────────────────────────────────────────┐
 │ 3. O app cria o usuário no LoginHUB via M2M e grava o cadastro dele     │
 │    - Dispara o e-mail de convite com o template do próprio app.          │
 └────────────────────────────────────┬────────────────────────────────────┘
                                      │
                                      ▼
 ┌─────────────────────────────────────────────────────────────────────────┐
 │ 4. Daqui em diante é o Magic Link normal (fluxo 2️⃣)                     │
 └─────────────────────────────────────────────────────────────────────────┘
```

**Onde se configura:** [`apps/ui/src/config/provisioning.ts`](apps/ui/src/config/provisioning.ts).
A chave é o `app_id` no LoginHUB. Um app **sem entrada** ali segue no fluxo
padrão — não é preciso mexer em mais nada para desativar.

```ts
export const PROVISIONED_APPS: Record<string, ProvisionedApp> = {
  "2": {                              // Sul Alimentos
    roleLabel: "Vendedor",
    endpoint: `${SUL_ALIMENTOS_API}/vendedor`,
    fields: [ /* cpf, phone, commissionRate */ ],
    buildPayload: (base, extra) => ({ /* formato que o app espera */ }),
  },
};
```

Pontos que valem atenção ao adicionar um app novo:

- **Só o papel provisionado passa pelo endpoint do app.** Os demais continuam
  no fluxo normal do LoginHUB — senão não haveria como convidar um administrador
  para um app provisionado. **Quais** demais é o app quem diz, em `hubRoles`
  (desde 17/09/2026): a Sul Alimentos oferece `operador` e `admin`, com a
  descrição no contexto dela, e esconde `user`/`suporte` — um `user` criado por
  ali entraria sem linha em `sellers` e cairia em "acesso não vinculado". Sem
  `hubRoles`, o app oferece todos. O modal de edição aplica o mesmo filtro
  (mantendo o papel atual do usuário, para o select não abrir vazio).
- **Transporte dedicado recusado cai para o remetente padrão.** Até 17/09/2026 a
  recusa do provedor (`553 Sender address rejected`, credencial vencida) matava
  o convite em silêncio — o app 2 ficou 30 dias sem um e-mail sair. Agora o
  `EmailService` reenvia pela conta padrão do hub, avisa no log qual
  `SMTP_APP_<id>_*` conferir, e `emailSent` continua honesto. É paliativo:
  o certo é o serviço de e-mail do domínio do app estar ativo no provedor.
- **Não há etapa de pré-visualização** nesse caminho: quem monta e envia o
  e-mail é o app, com o template dele.
- **Máscara ≠ número.** Campos com `mask` vão sem formatação para a API; campos
  numéricos não passam por `unmask`, senão `"7.5"` viraria `"75"`.
- **Erros por campo**: se o app responder `{ fields: { cpf: "Já cadastrado" } }`,
  a mensagem aparece no input correspondente. Sem isso, o modal cai em mensagens
  por status (401/403 = sessão sem permissão, sem resposta = app fora do ar).
- A URL base da Sul Alimentos pode ser sobrescrita por
  `VITE_SUL_ALIMENTOS_API_URL` no `.env`; sem ela vale o padrão de produção
  embutido no código.
- **O app pode marcar os seus na lista de usuários** (`roster`, 07/10/2026). O
  papel do hub não conta a história toda: "Vendedor" não é papel daqui, é uma
  linha na base do app — quem era admin na Sul e também vendia aparecia só como
  `Admin`, e a dúvida "preciso criar um usuário de vendedor para mim?" nascia
  justamente aí. Declarando `roster: { source, matchField, label }`, a tela
  busca esse GET uma vez (com o Bearer master), casa pelo e-mail e desenha um
  **segundo selo** ao lado do papel. A Sul aponta para
  `GET /api/vendedor/vinculos`. Se o app estiver fora do ar o selo
  simplesmente não aparece — a lista nunca deixa de carregar por causa dele.

---

### 6️⃣ Fluxo de 2FA (TOTP)

Opt-in, por conta. Quem não ativou **não percebe diferença nenhuma**: a resposta
do `/auth/login` continua idêntica byte a byte.

#### Ativação

```
[ POST /auth/2fa/setup ]  Bearer <jwt>
          │  gera secret (160 bits), grava CIFRADO como pendente
          ▼
   { secret, otpauthUri, label, issuer }
          │  o cliente desenha o QR a partir da otpauthUri
          ▼
[ POST /auth/2fa/verify-setup ]  { codigo: "123456" }
          │  confere o código, marca ativo
          ├─► gera 10 códigos de recuperação  ── exibidos UMA vez
          └─► carimba sessoes_validas_desde    ── derruba as sessões anteriores
```

#### Login com 2FA ativo

```
[ POST /auth/login ]  { email, password }
          │  senha OK, mas a conta tem 2FA
          ▼
   200 { requires2FA: true, challengeToken, expiresIn: 300, methods: [...] }
          │  ⚠️ NÃO há `token` aqui
          ▼
[ POST /auth/2fa/verify ]  { challengeToken, codigo }
   ou
[ POST /auth/2fa/verify-backup ]  { challengeToken, backupCode }
          ▼
   200 { token, expiresIn: 86400, usuario, app }   ← sessão normal de 24h
```

#### 2FA é exigido de todas as contas

Não há configuração por app: toda conta criada nasce com 2FA obrigatório, e o
reset de senha (o caminho de reconvite das contas antigas) também passa a exigir.

> ⚠️ **Todo app cliente precisa tratar a resposta de desafio.** Um cliente que
> assume `200` = token na mão vai ler `token` como `undefined` e gravar a string
> `"undefined"` no storage — o usuário fica travado numa sessão inválida, sem
> mensagem de erro. Atualize o cliente ANTES de reconvidar os usuários dele.

A migração [`003_2fa_backfill.sql`](db/003_2fa_backfill.sql) fecha o acervo
antigo. Sem ela a exigência só era gravada por convite ou reset, e toda conta
anterior ao 2FA entrava apenas com senha — `estadoDoLogin` devolve `'sessao'`
quando não existe linha em `usuarios_2fa`. "Obrigatório" valia para os novos e
para mais ninguém. Depois do backfill, quem ainda não enrolou cai no fluxo de
enrolamento no próximo login.

#### Detalhes que economizam depuração

- **Código de uso único de verdade.** `ultimo_step` guarda o maior step aceito, então
  o mesmo código não passa duas vezes nem dentro dos 30s em que continua
  matematicamente válido. Consequência prática: ativar o 2FA e logar no mesmo
  intervalo de 30s exige esperar o próximo código. GitHub e Google se comportam igual.
- **Tolerância de relógio de ±1 step** (30s para cada lado). Celular muito
  dessincronizado falha — o ajuste é no relógio do aparelho.
- **Multi-tenant.** O 2FA é por linha de `usuarios`. Quem tem o mesmo e-mail em
  vários apps enrola uma vez por app; o `label` da URI carrega o nome do app
  (`LoginHUB:MoneyAPP (fulano@x.com)`), senão o autenticador mostra N entradas idênticas.
- **O master está fora.** O login master não tem linha em `usuarios` (`sub: "0"`),
  então não comporta 2FA nesta versão. Ele segue protegido só pela `MASTER_API_KEY`.
- **Reset de senha não substitui o segundo fator.** Numa conta com 2FA ativo, o
  `/auth/setup-password` devolve `requires2FA` + `challengeToken` em vez de
  sessão. Sem isso o reset seria um atalho para pular o TOTP: bastaria controlar
  a caixa de entrada — ou ser um admin disparando reset — para entrar sem tocar
  no autenticador.
- **Perdeu o celular e os códigos?** `POST /admin/users/:id/reset-2fa`. Descarta
  o autenticador sem isentar do 2FA; a conta volta para "precisa enrolar". Não
  há caminho pelo próprio usuário, de propósito.

#### 2FA obrigatório

Todo convite exige o segundo fator — não é opcional. O convidado define a senha
e escaneia o QR **na mesma tela**; sem concluir, a conta não abre sessão.

```
e-mail de convite  →  /setup-password?token=…   (magic link, como sempre)
                          │  define a senha
                          │  setup-password devolve PASSE de 10 min + require2FASetup
                          ▼
                     mesma página mostra o QR   ← desenhado no NAVEGADOR
                          │  confirma o código
                          ▼
                     backup codes na tela
```

> 🔒 **O secret e o QR nunca entram no e-mail.** Esse mesmo e-mail carrega o magic
> link de senha e é o canal de recuperação da conta: pôr o segundo fator ali
> colocaria os dois fatores no mesmo lugar, e quem lesse a caixa postal teria
> ambos. O e-mail só ganha um aviso de "tenha o celular à mão".

Detalhes:

- **Quem abandona no meio** (senha definida, 2FA não configurado) recebe no login
  `{ require2FASetup, setupToken }` — um passe de 10 min que só abre as rotas de
  enrolamento, em vez de ficar preso sem saída. O `/auth/setup-password` devolve
  o mesmo passe, e não sessão: senão abrir o convite, definir a senha e fechar a
  aba renderia 24h de acesso (renováveis por mais sete pelo grace do refresh)
  sem segundo fator nenhum.
- **Passe não é sessão.** O `authMiddleware` recusa qualquer token com claim
  `action` — só as rotas de enrolamento abrem exceção para `2fa-setup`. Antes a
  claim era ignorada, e um `challengeToken` (que se obtém só com a senha) já
  lia `/auth/2fa/status`.
- **O usuário não desativa** um 2FA obrigatório: `/auth/2fa/disable` devolve
  `403 OBRIGATORIO`. E como a exigência agora vale para todas as contas, não há
  rota que a remova — a ação administrativa disponível é o *reset* (troca de
  autenticador), nunca a isenção.

#### Ativando pelo terminal

Não há tela de usuário no painel do hub (ele é só do master), então o enrolamento
sai por [`scripts/2fa-enroll.sh`](scripts/2fa-enroll.sh) — que fala direto com a
API e por isso não esbarra em CORS:

```bash
./scripts/2fa-enroll.sh voce@exemplo.com 8
```

Ele autentica, gera o secret, desenha o QR no terminal (se houver `qrencode`;
senão mostra a chave para digitação manual), pede o código e imprime os códigos
de recuperação.

#### Testando pelo curl

```bash
API=https://loginhub.astralwavelabel.com/api

# 1. login -> challenge
curl -s -X POST $API/auth/login -H 'Content-Type: application/json' \
  -d '{"email":"voce@exemplo.com","password":"...","app_id":"8"}'

# 2. segunda etapa
curl -s -X POST $API/auth/2fa/verify -H 'Content-Type: application/json' \
  -d '{"challengeToken":"<do passo 1>","codigo":"123456"}'

# 3. ativação (com uma sessão já aberta)
curl -s -X POST $API/auth/2fa/setup -H "Authorization: Bearer $JWT"
curl -s -X POST $API/auth/2fa/verify-setup -H "Authorization: Bearer $JWT" \
  -H 'Content-Type: application/json' -d '{"codigo":"123456"}'
```

**Componentes de referência** para o app cliente copiar
([`useTwoFactor.ts`](apps/ui/src/features/twoFactor/useTwoFactor.ts),
[`TwoFactorSetup.tsx`](apps/ui/src/features/twoFactor/TwoFactorSetup.tsx),
[`TwoFactorChallenge.tsx`](apps/ui/src/features/twoFactor/TwoFactorChallenge.tsx)).

Ficam em `apps/ui` para o TypeScript do monorepo validá-los a cada build, em vez
de apodrecerem dentro de um bloco de markdown. Os três são exercitados de
verdade em [`SetupPassword.tsx`](apps/ui/src/pages/SetupPassword.tsx) — a única
página do hub por onde passa usuário final: define a senha, escaneia o QR
(`TwoFactorSetup`) ou confirma o código quando a conta já tem 2FA
(`TwoFactorChallenge`). O resto do painel é só do master.

---

## 🔌 Integração em um App Cliente (ex: MoneyAPP)

### Fluxo de Login com Suporte a Desambiguação (TypeScript)

```ts
import { authApi } from '@loginhub/api-client';

async function handleLogin(email: string, password: string, appId?: string) {
  try {
    const response = await authApi.login(email, password, appId);
    
    // Sucesso no login
    localStorage.setItem('user_token', response.token);
    return response;
  } catch (error: any) {
    if (error.response?.data?.error === 'AMBIGUOUS_EMAIL') {
      // Exibe modal para o usuário escolher o aplicativo desejado
      const apps = error.response.data.availableApps;
      showTenantSelectorModal(apps, (selectedAppId) => {
        handleLogin(email, password, selectedAppId);
      });
      return;
    }
    throw error;
  }
}
```

### Auto-Refresh com `@loginhub/api-client`

Se o aplicativo cliente utilizar a biblioteca `@loginhub/api-client`, o interceptor Axios já renova o token automaticamente em caso de resposta `401 Unauthorized` por expiração do JWT.

---

## 👥 Modelo de Dados (PostgreSQL)

### Tabela `aplicativos` (Tenants)

| Coluna | Tipo | Descrição |
|---|---|---|
| `id` | `serial` (PK) | Identificador do aplicativo. |
| `nome` | `varchar(255)` | Nome exibido do app (obrigatório). |
| `documento` | `varchar(20)` | CNPJ/CPF da organização responsável. |
| `email` | `varchar(255)` | E-mail de contato do aplicativo. |
| `telefone` | `varchar(20)` | Telefone de contato. |
| `logo` | `text` | Imagem da logo em base64 (dataURL, auto-resized). |
| `bot_url` | `varchar(500)` | Link do bot de suporte (Telegram, WhatsApp, etc.). Com ele preenchido, a lista de usuários do app mostra o ícone do Telegram em cada linha: aceso para quem o bot aceita, apagado para quem não. A regra de cada bot fica em `apps/ui/src/config/bots.ts` (app 8, `@astralwavelabel_bot`: só admin; sem regra, todo usuário ativo). |
| `platform_url` | `varchar(500)` | Link da plataforma web/painel do cliente. |
| `status` | `varchar(20)` | Estado do tenant: `'ativo'` ou `'inativo'`. |
| `data_cadastro` | `timestamp` | Data de criação no sistema. |
| `data_atualizacao` | `timestamp` | Data da última alteração. |

---

### Tabela `usuarios`

| Coluna | Tipo | Descrição |
|---|---|---|
| `id` | `serial` (PK) | Identificador único do usuário. |
| `app_id` | `integer` (FK) | Referência para `aplicativos.id` (delete em cascata). |
| `nivel_acesso_id` | `integer` (FK) | Referência para `niveis_acesso.id`. |
| `nome` | `varchar(255)` | Nome completo do usuário. |
| `email` | `varchar(255)` | E-mail do usuário. *(Único por aplicativo)*. |
| `senha_hash` | `varchar(255)` | Hash bcrypt da senha (cost factor 10). |
| `telefone` | `varchar(20)` | Telefone de contato do usuário. |
| `status` | `varchar(20)` | Situação da conta: `'ativo'`, `'inativo'` ou `'bloqueado'`. |
| `ultimo_acesso` | `timestamp` | Timestamp atualizado a cada login com sucesso. |
| `data_cadastro` | `timestamp` | Data de cadastro. |

> 🔒 **Constraint de Unicidade**: `usuarios_email_app_id_unique` UNIQUE (`email`, `app_id`).

---

### Tabela `niveis_acesso` (Roles)

| ID | Nome | Descrição |
|---|---|---|
| 1 | `master` | Acesso de infraestrutura/sistema (autenticado por `MASTER_API_KEY`). |
| 2 | `admin` | Administrador da organização/tenant. |
| 3 | `user` | Usuário comum com acesso ao aplicativo. |
| 4 | `suporte` | Perfil de atendimento e suporte. |

---

### Tabelas de 2FA

`usuarios_2fa` — uma linha por linha de `usuarios` (por conta, não por e-mail):

| Coluna | Tipo | Descrição |
|---|---|---|
| `usuario_id` | `integer` (PK, FK) | Referência para `usuarios.id`, cascata no delete. |
| `secret_cifrado` | `text` | Secret TOTP em AES-256-GCM: `v1:<iv>:<tag>:<ciphertext>` em base64. Nunca em claro. |
| `ativo` | `boolean` | `false` enquanto o enrolamento não é confirmado. |
| `ultimo_step` | `integer` | Maior step TOTP já aceito — bloqueia replay dentro dos 30s. |
| `sessoes_validas_desde` | `timestamp` | Piso de validade: JWT com `iat` anterior é recusado. |
| `confirmado_em` | `timestamp` | Quando o 2FA foi ativado. |

> A linha **não é apagada** ao desativar (só `ativo = false`): `sessoes_validas_desde`
> precisa sobreviver, senão desativar o 2FA ressuscitaria as sessões que a ativação derrubou.

`usuarios_2fa_backup_codes` — 10 por usuário, HMAC-SHA256 com `TWOFA_ENC_KEY` de pepper:

| Coluna | Tipo | Descrição |
|---|---|---|
| `id` | `serial` (PK) | — |
| `usuario_id` | `integer` (FK) | Cascata no delete. |
| `codigo_hmac` | `varchar(64)` | HMAC do código normalizado (maiúsculas, sem hífen). |
| `usado_em` | `timestamp` | `NULL` enquanto não gasto. Uso único. |

DDL em [`db/001_2fa.sql`](db/001_2fa.sql), com
[`002_2fa_obrigatorio.sql`](db/002_2fa_obrigatorio.sql) (coluna `obrigatorio`) e
[`003_2fa_backfill.sql`](db/003_2fa_backfill.sql) (exigência para o acervo
antigo) por cima — dois `CREATE TABLE`, nenhum `ALTER` em
`usuarios`. Rollback é derrubar as duas tabelas.

---

## 🧰 Pacote `@loginhub/auth-kit`

**Fonte canônica da integração com o hub.** Os apps clientes não instalam este
pacote por npm: recebem uma **cópia dos arquivos** pelo `scripts/sync-auth-kit.sh`.
Vendorizar sem sincronizar foi exatamente o que produziu três forks divergentes
do cliente antigo — uma delas ainda chamando `/auth/change-password`, rota que
não existe mais.

```bash
./scripts/sync-auth-kit.sh          # propaga para os apps e para os bots
./scripts/sync-auth-kit.sh --check  # falha se alguma cópia divergir (use no CI)
```

### A lista de destinos — o caminho errado não falha

Os destinos ficam na variável `DESTINOS`, dentro do próprio script, um por linha,
no formato `caminho_relativo|origem`. O caminho é relativo a
`/mnt/nvme2tb/docker-services` (o `BASE`, dois níveis acima da raiz do hub).

> ⚠️ **Destino inexistente não dá erro — ele é criado.** No modo de propagação o
> script roda `mkdir -p "$(dirname "$destino")"` antes do `cp`. Um caminho errado
> não interrompe nada: gera uma árvore fantasma com a cópia dentro, e o app de
> verdade continua com a versão anterior, sem sinal nenhum. Quem acusa isso é o
> `--check`, que lista o caminho como `FALTA` e sai com código != 0.

Por isso o nome da pasta importa mais do que parece. **Os apps do LifeBusinessSuit
usam o prefixo `LBS_` no diretório, mesmo quando o produto não usa no nome:**

| Produto | Diretório em disco |
|---|---|
| MoneyAPP | `LifeBusinessSuit/LBS_MoneyAPP` |
| TodoAPP | `LifeBusinessSuit/LBS_TodoAPP` |

Em 29/08/2026 a lista foi corrigida: catorze destinos ainda apontavam para os
nomes sem prefixo, de antes da padronização. As cópias nos apps estavam certas —
quem estava errada era a lista, e o `--check` vivia vermelho com catorze `FALTA`
falsos. Alarme sempre vermelho é alarme que ninguém lê: se uma cópia divergisse
de verdade, sumiria no meio do ruído.

### `hubAuthServer.ts` — guarda das APIs clientes

> ⚠️ **Sem isto, o 2FA não protege o app cliente.**
>
> Todo app valida o JWT do hub com o MESMO `JWT_SECRET` — é o que faz a
> identidade central funcionar. Mas o hub assina com essa chave **três passes de
> etapa única**, e um `jwt.verify` cru aceita os três:
>
> | Token | Como se obtém | Validade |
> |---|---|---|
> | `action: '2fa-challenge'` | **só a senha** | 5 min |
> | `action: '2fa-setup'` | **só a senha** | 10 min |
> | `action: 'setup-password'` | **só o e-mail de convite** | 24 h |
>
> O `2fa-setup` carrega `sub`, `email`, `app_id` e `role` — indistinguível de
> uma sessão para quem só confere assinatura. O hub recusa esses tokens nas
> próprias rotas; a guarda leva a mesma regra para o outro lado da fronteira.

```ts
import { verifyHubToken, HubAuthError, bearerDoRequest } from './lib/hubAuthServer';

const hubConfig = { secret: process.env.JWT_SECRET, appId: process.env.LOGINHUB_APP_ID };

const token = bearerDoRequest(req);
const sessao = verifyHubToken(token, hubConfig);  // recusa `action`, confere tenant
```

Falha **fechada** (500) quando falta `secret` ou `appId`: um
`process.env.JWT_SECRET || 'fallback'` aceita token forjado por quem ler o
código, e um `appId` ausente desliga a checagem de tenant sem ninguém perceber.

### `hubAuthClient.ts` — cliente dos frontends

`/auth/login` e `/auth/setup-password` respondem **200 em três desfechos** e só
um traz sessão. Cliente que assume "200 = token na mão" grava `undefined` no
storage — e como `!!'undefined'` é `true`, o app se dá por autenticado com lixo
e entra num laço de 401 sem mostrar erro nenhum.

O kit devolve união discriminada, então o compilador cobra os três:

```ts
const hub = createHubAuth({ baseUrl: LOGINHUB_API, appId: 3, tokenKey: 'meu_token' });

const r = await hub.login(email, senha);
if (r.status === 'desafio')  { /* pedir código → hub.twoFactor.verify(...) */ }
if (r.status === 'enrolar')  { location.href = `${HUB_UI}/enrolar-2fa?token=${r.setupToken}`; }
if (r.status === 'sessao')   { /* sessão já gravada */ }
```

Sem framework e sem axios — só `fetch`. O mesmo arquivo roda em Vue, React e
página estática; o que muda é a config.

O `refresh` também é do kit, com **single-flight**: quando a sessão vence,
várias requisições caem em 401 juntas, e sem coordenação cada uma dispararia a
própria renovação. O coordenador mora no kit — antes eram três `performRefresh`
copiados, cada um com a sua versão do que gravar no storage.

```ts
// dentro do interceptor de 401, com o axios local reenviando a requisição
const novo = await hub.refresh();          // ou hub.refresh(tokenExplicito)
if (!novo) { /* deslogar — inclui SESSAO_REVOGADA */ }
config.headers.Authorization = `Bearer ${novo}`;
return api.request(config);
```

### `hubAuthBot.ts` — os bots de Telegram

Camada fina sobre o `hubAuthClient`, para os bots (MoneyAPP, TodoAPP).
Existe por uma diferença que não é de estilo:

| | frontend | bot |
|---|---|---|
| pessoas por processo | 1 | N conversas simultâneas |
| storage da sessão | `localStorage` | **nenhum** — o token volta para quem chamou |

Um storage ambiente num bot entregaria a sessão de quem entrou por último a
todos os outros chats. Aqui o storage não guarda nada; na prática o bot nem
precisa do token depois: a sessão serve para descobrir de quem é a conta e
gravar o vínculo `telegram_id → loginhub_id`, e daí em diante é o vínculo que
autoriza.

```ts
const hub = criarHubAuthBot({ baseUrl: LOGINHUB_API, appId: 3, appLoginUrl: APP_LOGIN_URL });

const r = await hub.login(email, senha);
if (r.status === 'enrolar')  { responder(hub.linkEnrolamento()); }  // manda para o login do app
if (r.status === 'desafio')  { guardar(r.challengeToken); /* pedir o código */ } // 5 min
if (r.status === 'sessao')   { vincular(hub.donoDaSessao(r.session)); }

// o código de 6 dígitos e o de recuperação (XXXXX-XXXXX) têm rotas diferentes
const sessao = await hub.segundoFator(challengeToken, oQueAPessoaDigitou);
```

O desafio se resolve **no chat** (código de uso único, apagado da conversa logo
depois), mas o enrolamento **não**: desenhar o QR no Telegram poria o secret do
TOTP no mesmo canal por onde o bot conversa — a mesma razão pela qual ele não
vai por e-mail. O bot manda o link da tela do hub, abaixo.

### Tela de enrolamento compartilhada

Um app que recebe `require2FASetup` tem um passe de 10 minutos e nenhuma tela
para gastá-lo. Em vez de oito implementações de QR divergindo, todos apontam
para a **mesma página do hub**:

```
https://loginhub.astralwavelabel.com/enrolar-2fa?token=<setupToken>&retorno=<url-do-app>
```

---

## 🧰 Pacote `@loginhub/api-client`

SDK do **painel admin do hub** (rotas de apps e usuários, `x-api-key`). Para a
integração de um app cliente use o [`auth-kit`](#-pacote-loginhubauth-kit) acima
— é ele que trata os três desfechos do login e recusa os passes de etapa única.

- ✅ Injeção automática de `Authorization: Bearer <token>`
- ✅ Interceptor com **Auto-Refresh transparente em 401** (evita chamadas duplicadas simultâneas)
- ✅ Métodos tipados para Auth, Apps e Usuários

```ts
import { authApi, userApi, appApi } from '@loginhub/api-client';

// Realizar Login
const response = await authApi.login('usuario@email.com', 'senha123');

// Se houver ambiguidade de tenant:
if (response.error === 'AMBIGUOUS_EMAIL') {
  const selectedAppId = response.availableApps[0].id;
  const loginResult = await authApi.login('usuario@email.com', 'senha123', selectedAppId);
}

// Obter dados do usuário logado
const user = authApi.getUser();
```

---

## 🎨 UI (Admin Dashboard)

Disponível em: [`https://loginhub.astralwavelabel.com/login`](https://loginhub.astralwavelabel.com/login)

- 📊 Dashboard de métricas e status dos aplicativos e usuários cadastrados.
- 🏢 Gestão de Apps (suporte a upload/resize de logos, `bot_url` e `platform_url`).
- 👥 Gestão de Usuários por Tenant (criação, edição, alternância de status, exclusão).
- 📨 Visualização prévia de e-mail de convite renderizado dinamicamente antes do envio.
- 🤝 Convite com provisionamento: em apps configurados em `config/provisioning.ts`, o modal
  pede os campos que o app exige (CPF, comissão...) e delega a criação a ele. Ver fluxo 5️⃣.
- 🌗 **Tema claro/escuro**: segue o sistema; o botão do canto inferior direito fixa a escolha.
- 📱 **PWA com oferta de instalação** (`features/pwa`, mesmo modelo do artist.astralwavelabel.com):
  Chrome/Edge no Android e no desktop abrem o diálogo nativo em um clique; no iPhone e no iPad
  (Chrome inclusive, e o iPadOS que se anuncia como Mac) o banner vira passo a passo do menu
  certo. "Agora não" vale 30 dias, por host; instalado, o banner some.

### Interface: Vue 3 + Apple HIG (desde 04/11/2026)

O painel saiu de React para **Vue 3** (`<script setup>`, Vue Router, `@heroicons/vue`). O layout
segue a skill **apple-hig-design** (Human Interface Guidelines):

| Regra da HIG | Onde mora |
|---|---|
| Escala tipográfica do iOS (Body 17, Large Title 34…) | `tailwind.config.js` → `text-body`, `text-headline`, `text-large-title`… |
| Cor por papel, não por tom (`label`, `label-2`, `canvas`, `surface`, `separator`, `accent`, `danger`…) | `src/index.css` (claro, escuro e alto contraste) |
| Contraste AA: no claro, as variantes de alto contraste da Apple (#0071e3, #d70015, #248a3d, #c93400) | `src/index.css` |
| Alvo de toque de 44pt | `min-h-toque` em botão, linha e campo |
| Barra de navegação com título grande que encolhe ao rolar | `components/ui/UiNavBar.vue` |
| Seções agrupadas ("inset grouped") e linhas de lista | `UiSection.vue`, `UiRow.vue` |
| Folha que sobe de baixo no celular / cartão no desktop | `UiSheet.vue` (todo formulário em modal) |
| Alerta do iOS (substituiu as seis modais antigas) | `UiAlert.vue` |
| "Reduzir movimento" respeitado | `src/index.css` |

Validação: `npm run build -w ui` (roda `vue-tsc` antes do `vite build`).

---

## 🏢 Admins de organização (desde 19/11/2026)

**Organização = categoria do painel.** O admin de organização é uma conta comum do app
**"LoginHUB · Painel"** (`aplicativos.painel_do_hub = TRUE`, sem categoria), com 2FA obrigatório,
e a tabela `admins_organizacao` diz de quais organizações ele cuida (`db/012_admins_organizacao.sql`).

| | |
|---|---|
| Login | Aba **Administrador**: `POST /auth/login` com `{ email, password, painel: true }` → desafio 2FA → sessão. O hub troca o `app_id` pelo do painel, seja qual for o enviado |
| Quem sou eu | `GET /admin/eu` → `{ master, nome, email, organizacoes: [{ id, nome }] }` (master = todas) |
| Convidar | `POST /admin/organizacoes/:categoriaId/admins` `{ nome, email }` — pessoa nova recebe o convite do hub; quem já tem conta no painel só ganha a organização |
| Listar / tirar | `GET` e `DELETE /admin/organizacoes/:categoriaId/admins[/:usuarioId]` (ninguém se tira sozinho) |
| Pode | Apps da organização: usuários (criar, editar, status, reset de senha e de 2FA, excluir), lista negra e aparelhos, admins |
| Não pode (só master) | Apps (criar/editar/status/ordem/excluir), categorias, vendas, `GET /admin/users` global, contas do app do painel |

Como a API garante (`apps/api/src/routes/index.ts`):

- **Dois roteadores no `/admin`**: `orgRouter` (só as rotas abertas à organização, cada uma com a
  guarda do alvo: `exigirAppNoEscopo`, `exigirUsuarioNoEscopo`, `exigirOrganizacaoNoEscopo`) e
  `adminRouter` com `soMaster` para todo o resto. **Rota nova nasce só do master.**
- O `adminMiddleware` confere no banco, a cada pedido, conta ativa + app do painel ativo + 2FA ativo
  + piso de sessão + organizações, e põe `req.escopo`. Tirar da organização vale na hora.
- Para o admin de organização, `emailHtml` e `password` do `POST /admin/users` (e o `emailHtml` do
  reset) são descartados: o convite sai pelo modelo do hub, a senha é a pessoa quem define.
- Alvo inexistente e alvo de outra organização recebem o mesmo 403 (`FORA_DA_ORGANIZACAO`).

### 🔐 Cofre de senhas (desde 19/11/2026, v1.3.0)

Botão **Cofre** no painel (só o master). Duas portas: a Master Key abre o painel, a **palavra-passe** abre o
cofre — e ela nunca sai do navegador. Argon2id (64 MiB, 3 passadas) → chave mestra → chave da conta → chave
de cada cofre → itens, tudo em XChaCha20-Poly1305 com dados associados (dono, cofre, item), envelope `v1.`.
O **kit de recuperação** (256 bits em base32) é a outra porta da chave da conta. O servidor
(`db/013_cofre.sql`, `/admin/cofre/*`, `CofreService`) só guarda e devolve texto cifrado e confere a forma
dele; nem a Master Key nem o banco abrem um item. Itens: título, usuário, senha (gerador), URL, notas e a
chave do 2FA, com o código de 6 dígitos ao vivo. Tranca sozinho com 5 min parado e ao sair da tela. Teste:
`npx tsx scripts/teste-cofre-cripto.ts`.

#### Cofre dos usuários dos apps e CLI `hub-pass` (v1.4.0)

- **Por app**: o master liga "Cofre de senhas" na edição do app (`aplicativos.cofre_liberado`, `db/014`). Ligado,
  cada usuário daquele app (um DJ da Astral Wave, por exemplo) cria o **próprio** cofre em
  `loginhub.astralwavelabel.com/meu-cofre`, entrando com a conta do app + 2FA e escolhendo a palavra-passe dele.
  Dono `u:<id>`; ninguém mais lê (nem o master).
- **Rotas `/cofre/*`** atrás do `cofreAuth`: sessão master, sessão de usuário de app liberado ou máquina aprovada.
- **CLI `hub-pass`** (`cli/hub-pass`, TypeScript, um arquivo só para `node` ≥ 20, gerado por `build.sh`), no molde
  do `pass-cli`: `login` aprova a máquina uma vez (e-mail + senha + 2FA + palavra-passe; `master` usa a Master
  Key); a máquina guarda token + chave do aparelho em `~/.config/hub-pass/sessao.json` (600) e o servidor
  (`cofre_aparelhos`) só o hash do token e a chave da conta embrulhada pela chave do aparelho. Revogar (na tela,
  ícone do terminal, ou `hub-pass logout`) zera o embrulho. Comandos: `vault list|create`, `item
  list|view|totp|create|update|delete` (aceita `--vault-name`/`--item-title` do pass-cli), `password generate`,
  `run` (`VAR=hub://Cofre/Item/campo`). Instalação nas máquinas: `~/sh/hub-pass-instalar.sh` (awlsrv, bf, Mac).
- Teste ponta a ponta: `LOGINHUB_MASTER_KEY=… npx tsx scripts/teste-cofre-cli.ts`.

#### Cofre aberto pela digital (v1.5.0)

Pedido do dono: "a biometria deve ir para o próprio app cofre". Com o cofre aberto, o ícone da digital na barra
cadastra o **Touch ID/Face ID** deste aparelho; daí em diante o cofre trancado mostra **Abrir com a digital** (em
`/cofre` e em `/meu-cofre`). A palavra-passe e o kit continuam valendo.

- **Como funciona**: passkey só do cofre (rpId `loginhub.astralwavelabel.com`, não é login) com a extensão
  **PRF** do WebAuthn. Depois da digital, o aparelho devolve um segredo fixo de 32 bytes para o sal daquela
  digital; o navegador passa pelo HKDF-SHA256 (`chaveDoPrf`, etiqueta `loginhub-cofre-prf-v1`) e embrulha a
  chave da conta (dado associado `cofre-conta:<dono>:prf:<credencial>`). O segredo nunca sai do aparelho.
- **Servidor** (`db/015_cofre_digitais.sql`, `cofre_digitais`): guarda só id da credencial, sal e embrulho;
  rotas `GET|POST /cofre/digitais`, `DELETE /cofre/digitais/:id`, `POST /cofre/digitais/:id/uso`. Máquina do
  CLI não cadastra nem tira digital. Tirar zera o embrulho.
- **Onde funciona**: Senhas do iCloud (Safari 18+ e Chrome no Mac/iPhone) e Gerenciador de Senhas do Google.
  Gerenciador que não devolve PRF cai no aviso e o cofre segue pela palavra-passe.
- Testes: `scripts/teste-cofre-cripto.ts` ganhou os casos da digital (HKDF determinístico, embrulho preso ao
  dono e à credencial).

O plano das próximas frentes (biometria em todos os apps e cofre de senhas cifrado de ponta a
ponta, com CLI `hub-pass`) está em [`docs/plano-organizacoes-cofre.md`](docs/plano-organizacoes-cofre.md).

---

#### Entrada pelo cofre (v1.6.0)

Pedido do dono em 19/11/2026: a biometria do Escritórios 3D deve morar no **próprio cofre do LoginHUB**, não numa passkey que o Proton Pass (ou a Apple) guarda. Uma página web não pode se registrar no navegador como guardador de passkeys, então a chave de entrada da conta vai **cifrada dentro do cofre** e o cofre assina a entrada.

| Peça | O que faz |
|---|---|
| `db/016_cofre_entradas.sql` | `cofre_entradas`: id, dono do cofre, conta de app (`usuario_id`), chave pública Ed25519 (base64url), nome, uso, `revogada_em` |
| `apps/ui/src/features/cofre/entrada.ts` | Gera o par Ed25519 (WebCrypto), assina a linha `loginhub-cofre-entrada-v1\|<acao>\|<app>\|<conta>\|<desafio>` |
| Item do cofre | A chave privada vai no campo `entrada` de um item ("<app> · entrada pelo cofre", selo **entrada pelo cofre**). Apagar o item tira a entrada no hub |
| `/cofre/entrada?passe=…` (`CofreEntradaPage.vue`) | Página para onde o app manda a pessoa. Sem sessão do hub, vai ao login (Master Key) e volta. Abre o cofre com a digital (ou a palavra-passe), guarda a chave (cadastro) ou assina a entrada (entrar) e devolve para a origem do app cadastrada no hub (`platform_url`), com a assinatura no `#` |
| `/auth/cofre-entrada/*` | `login/opcoes` e `login/verificar` (públicas, rate limit da passkey; a verificação devolve a mesma sessão do login com senha + 2FA), `registro/opcoes`, `GET /`, `DELETE /:id` (sessão completa) |
| `/cofre/entradas*` | `pedido` (o que a página mostra), `POST` (guarda a chave pública; exige a assinatura do desafio do cadastro), `DELETE /:id`. A máquina do CLI não cadastra nem tira |

- O passe é o mesmo das passkeys: JWT de 5 minutos com o desafio, de uso único (`jti` queimado). A assinatura amarra ação, app, conta e desafio: não serve para outro app, outra conta nem outra vez.
- Cadastrar exige a sessão completa do app **e** o cofre aberto. O "Resetar 2FA" do painel tira as passkeys e as entradas pelo cofre da conta.
- A digital do cofre passou a pedir o leitor do aparelho (`authenticatorAttachment: 'platform'` e `hints: ['client-device']`): o Touch ID aparece e o Proton Pass não toma o pedido. A passkey do Proton não devolve o PRF.
- Liga por app junto com a passkey (`aplicativos.webauthn_rp_id` + `platform_url` https). Primeiro app: o Escritórios 3D (app 18), que tem o botão "Entrar pelo cofre do LoginHUB" e o ☰ Menu → 🔐 Biometria → "Guardar a entrada no cofre do LoginHUB".
- **Entrar com o login guardado (v1.6.1, 19/11/2026).** Se o app pede para entrar e o cofre ainda não tem a chave de entrada, mas tem um item de login com o endereço do app (e-mail, senha e 2FA), a página `/cofre/entrada` oferece "Entrar como <e-mail>": o cofre aberto faz o login completo do item no hub, pede o passe de cadastro, guarda a chave de entrada, sai da sessão e assina o pedido do app (`apps/ui/src/features/cofre/entradaPorItem.ts`). Das próximas vezes só assina. As chamadas saem por `fetch`, fora do cliente do painel: a sessão da conta do app nunca toma o lugar da sessão do dono do cofre.
- **Digital que não abre e itens repetidos (24/11/2026).** Na página `/cofre/entrada`, a digital cancelada ou não achada pelo navegador mostra o aviso (antes ficava em silêncio e parecia botão morto). Com mais de um item de login do mesmo endereço, o que tem o 2FA guardado vem primeiro e cada botão diz o item e o cofre ("Entrar como <e-mail> · <item> (<cofre>)", com "sem 2FA" quando falta).
- **Ícone dos itens (v1.6.1).** Cada item do cofre mostra o ícone do endereço (`apps/ui/src/components/CofreItemIcone.vue`): o logo cadastrado no hub quando o endereço é de um aplicativo do hub; para outro site, o `/favicon.ico` do próprio site, sem referrer e sem serviço de terceiros; sem endereço ou sem arquivo, as iniciais do título. Desde a v1.7.1, o item cujo endereço é o do próprio LoginHUB mostra o logo oficial do hub (o ícone do PWA).
- Segundo app: o MoneyAPP (app 3, v0.3.37), com o botão "Entrar pelo cofre do LoginHUB" no login e o card nas Configurações.
- Teste: `NODE_PATH=cli/hub-pass/node_modules npx tsx scripts/teste-cofre-entrada.ts` (a assinatura da UI confere do jeito do hub; outro app, conta, desafio ou chave não conferem).

#### Cofres no molde do Proton Pass (v1.7.0)

Pedido do dono em 20/11/2026: criar e organizar cofres como no Proton Pass. Só a interface mudou; o servidor continua guardando o mesmo texto cifrado.

- **Lista de cofres** (`apps/ui/src/components/cofre/CofreLista.vue`): "Todos os itens" em cima (é como o cofre abre) e um cofre por linha, com ícone, cor e total de itens. O **+** cria um cofre; o menu **⋮** de cada um edita ou apaga. No computador é a coluna da esquerda; no celular abre numa folha, pelo botão do cofre atual.
- **Novo cofre / Editar cofre** (`CofreFolha.vue`): nome, cor (10) e ícone (26). As tabelas moram em `apps/ui/src/features/cofre/aparencia.ts`.
- **Onde ficam o ícone e a cor**: como identificadores (`icone`, `cor`) dentro dos dados cifrados do cofre, ao lado do nome e da chave. O servidor não fica sabendo; cofre antigo (ou criado pelo `hub-pass vault create`) não tem os campos e aparece com o padrão (carteira roxa). Identificador desconhecido também cai no padrão.
- **Mover item de cofre**: a folha do item ganhou o campo **Cofre** (quando há mais de um). Trocar o cofre de um item que já existe recifra o item com a chave do cofre novo e regrava (`PUT /cofre/itens/:id` com o `cofre_id` novo). Em "Todos os itens", o item novo nasce no primeiro cofre e o campo deixa escolher outro.
- Em "Todos os itens" e na busca, cada item mostra o selo com o nome do cofre dele.
- **Ordem dos cofres (v1.9.1, 23/11/2026, pedido do dono, que tem muitos cofres)**: o botão das setas no topo da lista (ou "Mover" no menu ⋮) entra no modo **Ordenar**: cada cofre ganha subir, descer e ir para o topo, e **Salvar ordem** grava tudo de uma vez. A posição vai como `ordem` (número) dentro dos dados cifrados do cofre; só os cofres que mudaram de posição são regravados (`reordenarCofres` em `useCofre.ts`). Cofre sem `ordem` (antigo, ou criado pelo `hub-pass`) fica depois dos ordenados, por nome; cofre novo criado na tela entra no fim. O CLI continua listando por nome.
- **Rolagem da lista (v1.10.1, 24/11/2026)**: com muitos cofres, no computador e no app instalado a lista rola dentro da coluna (altura presa à tela), com a barra sempre à vista (`.rolagem-visivel` em `index.css`) e "Todos os itens" preso no topo. No celular a lista vem na folha, que já rola.
- **Imagem no lugar do ícone (v1.10.2, 24/11/2026)**: na folha do cofre, **Escolher uma imagem** (o logo da empresa, por exemplo). O arquivo vira uma miniatura quadrada de 128 px no navegador (`miniaturaDoCofre` em `aparencia.ts`, WebP ou JPEG, até 28 KB) e vai como `imagem` dentro dos dados cifrados do cofre; o servidor não a vê. Só um `data:` de imagem válido é mostrado (`CofreIcone.vue`); **Tirar a imagem** volta ao ícone.
- **Ícone como atalho (v1.9.1)**: tocar no ícone do cofre na lista abre direto a folha de nome, ícone e cor (o mesmo do menu ⋮ → "Nome, ícone e cor").

#### Ligaduras e ícones da Nerd Font (v1.8.0)

Pedido do dono em 20/11/2026: títulos como `SRV => Jellyfin` devem mostrar a seta (ligadura), como no terminal. O painel inteiro passou a ter a **JetBrainsMono Nerd Font Mono** (a mesma do OmegaShell; `apps/ui/public/fontes/`, licença OFL) na frente da fonte do sistema, presa por `unicode-range` a `<`, `=`, `>` e às faixas de ícone da Nerd Font (`apps/ui/src/index.css`, família `LoginHUB Nerd`, primeira do `font-sans` no `tailwind.config.js`).

- Viram ligadura: `=>`, `<=`, `>=`, `==`, `<=>` e as outras feitas só de `<`, `=`, `>`. As que usam `-`, `!` ou `|` (`->`, `!=`) não, porque esses caracteres ficaram na fonte do sistema para não mudar o texto corrido.
- Ícones da Nerd Font colados num título ou numa nota aparecem.
- O resto do texto continua na fonte do sistema (HIG), e o arquivo (1 MB por peso) só é baixado na tela que tiver um desses caracteres.
- Campos em `font-mono` (usuário, senha, 2FA) ficam fora de propósito: senha nunca aparece com ligadura.
- **Correção na v1.9.1**: a ligadura não aparecia em quase nenhum texto, porque a escala tipográfica da HIG usa `letter-spacing` negativo e o navegador desliga as ligaduras sempre que há `letter-spacing`. O `body` passou a pedir o `calt` por nome (`font-feature-settings: 'calt' 1`), que continua valendo; o `.font-mono` desliga de volta (`font-feature-settings: normal; font-variant-ligatures: none`).

#### Máquina do CLI aprovada pelo navegador, por cofre (v1.9.0)

Pedido do dono em 23/11/2026: os outros servidores (bf, PDV, Mac) usam o cofre sem ninguém digitar a Master Key nem a palavra-passe neles; quem aprova é o cofre aberto no navegador (com a digital, se ela estiver cadastrada), e cada máquina só recebe os cofres escolhidos.

**Como se usa**

1. Na máquina: `hub-pass login`. Ela mostra um **código de 12 letras** (`XXXX-XXXX-XXXX`) e um link, e fica esperando (10 minutos).
2. No navegador: abrir o cofre (`/cofre`, ou `/meu-cofre` para conta de app; o link `?aprovar=<código>` já leva o código), tocar no ícone do terminal, digitar o código, marcar os cofres da máquina (ou "Todos os cofres") e **Aprovar a máquina**.
3. A máquina termina o `login` sozinha e passa a ler o cofre. O botão **Cofres** da lista muda o alcance depois; **Revogar** desliga na hora.

**Como funciona**

| Peça | O que faz |
|---|---|
| `db/017_cofre_aparelho_pedidos.sql` | `cofre_aparelho_pedidos` (pedido sem dono, 10 min: chave pública X25519, hash do token, código) e, em `cofre_aparelhos`, `chave_publica`, `selo` e `cofres` (ids liberados; `NULL` = a conta inteira) |
| `apps/ui/src/features/cofre/pareamento.ts` | A mesma cripto para a tela e para o CLI: par X25519 (WebCrypto), código do pedido e o **selo** — X25519 efêmero → HKDF-SHA256 → XChaCha20-Poly1305, com dados associados (dono + id da máquina), formato `x1.<pública efêmera>.<nonce>.<cifra>` |
| Código | 12 letras base32 (60 bits) do sha256 do id do pedido e da chave pública. O hub usa para achar o pedido; a tela refaz a conta com a chave que recebeu. Se o servidor trocasse a chave pública no caminho, o código não bateria e a tela recusa (`PEDIDO_ADULTERADO`) |
| Selo | O que a máquina pode abrir, cifrado **para a chave pública dela**: a chave da conta (todos os cofres) ou só as chaves e os nomes dos cofres escolhidos. A privada nunca sai da máquina (`~/.config/hub-pass/sessao.json`, 600); o token de acesso também é sorteado nela, e o hub só guarda o hash |
| `components/cofre/CofreAparelhos.vue` | A folha "Aparelhos do CLI": código, escolha dos cofres, aprovar, **Cofres** (mudar o alcance) e revogar |
| Rotas | `POST /cofre/aparelhos/pedidos` (**pública**, com rate limit: a máquina ainda não tem credencial; o pedido sozinho não abre nada), `GET /cofre/aparelhos/pedidos/:codigo`, `POST /cofre/aparelhos/pedidos/:id/aprovar`, `PUT /cofre/aparelhos/:id/acesso` (as três só com sessão de pessoa: uma máquina não aprova nem muda alcance) |

- **Alcance por cofre no servidor também**: para máquina com `cofres` preenchido, o `GET /cofre` só entrega os cofres e itens liberados, sem os embrulhos da conta (palavra-passe, kit) nem as digitais; gravar ou apagar item fora deles dá 404, e criar, alterar ou apagar cofre dá 403. A máquina não leria os outros de qualquer jeito (não tem as chaves): o filtro evita entregar até o texto cifrado.
- **Prova da chave pública**: na aprovação a tela grava também um HMAC da chave pública da máquina, feito com uma chave derivada da chave da conta (`cofre_aparelhos.prova`). Ao mudar o alcance, a tela só cifra de novo para uma chave pública cuja prova confere (`APARELHO_ADULTERADO` se não): o servidor não consegue trocar a chave de uma máquina já aprovada.
- **Máquina não troca a palavra-passe**: `PUT /cofre/conta` passou a recusar credencial de máquina (403).
- **Limite conhecido**: no alcance por cofre o nome do cofre vai dentro do selo. Cofre renomeado ou criado depois só chega à máquina quando se salva de novo em **Cofres**.
- **Forma antiga**: `hub-pass login --email <e-mail ou "master">` continua valendo (senha, 2FA e palavra-passe digitados na máquina; sempre a conta inteira). Máquinas aprovadas assim seguem funcionando e aparecem sem o botão **Cofres**.
- Testes: `NODE_PATH=cli/hub-pass/node_modules npx tsx scripts/teste-cofre-pareamento.ts` (selo e código, sem servidor) e o ponta a ponta `scripts/teste-cofre-cli.ts`, que agora faz o papel da tela na aprovação e confere o alcance.

#### Digital do master: entrar no painel com a biometria (v1.10.0)

Pedido do dono em 24/11/2026: o master entra no painel com Touch ID / Face ID no lugar de digitar a Master Key. A chave **continua valendo** (painel e serviços); a digital é um caminho a mais, e é com a chave que se cadastra a digital de novo se os aparelhos se perderem.

- **Como se usa**: entrar uma vez com a Master Key, tocar no ícone da digital no topo do painel e em **Ativar a digital do master neste aparelho** (cada aparelho cadastra a sua). Daí em diante a aba Master Key da tela de login mostra **Entrar com a digital**, com a chave embaixo como reserva.
- **Banco**: `db/020_master_passkeys.sql`, tabela `master_passkeys` (o master não é linha de `usuarios`).
- **Servidor**: `MasterPasskeyService` confere a assinatura do aparelho (`@simplewebauthn/server`, verificação do usuário exigida, domínio e origem do `UI_PUBLIC_URL`, desafio de uso único no mesmo passe das outras passkeys) e o `AuthService.sessaoMaster()` emite a mesma sessão do login com a chave, presa à chave vigente (trocar a Master Key derruba também as sessões abertas pela digital).
- **Rotas**: públicas com rate limit em `/auth/master-passkey/` (`disponivel`, `login/opcoes`, `login/verificar`); só do master em `/admin/master-passkeys` (`registro/opcoes`, `registro/verificar`, listar, `DELETE /:id`).
- **Tela**: `apps/ui/src/features/masterDigital.ts` (conversa com o aparelho), `components/seguranca/MasterDigitalSheet.vue` e o botão na `LoginPage.vue`.
- O cofre também tem passkeys neste domínio (a digital que abre o cofre, com PRF). O login do master manda a lista das credenciais dele (`allowCredentials`) para o aparelho não oferecer uma do cofre.

#### Digital do cofre no iPhone (v1.9.4)

Pedido do dono em 24/11/2026: a digital funcionava no computador e, no iPhone, era cadastrada mas não abria o cofre (a digital "iPhone · Safari" ficava com último uso "nunca").

- **Cadastro em dois toques** (`criarDigital` + `concluirDigital`): a passkey é criada e depois **lida**; o embrulho da chave da conta é feito com o segredo da leitura, o mesmo caminho que a abertura repete. O segredo que alguns navegadores devolvem já na criação deixou de ser usado. Se o navegador só aceitar a leitura depois de um toque novo, a folha mostra **Confirmar a digital**.
- **Digital deste navegador** (`cofre_digital_local` no `localStorage`, só o id da credencial): a abertura pede só a digital cadastrada aqui, com o sal dela em `eval`, em vez da lista de todos os aparelhos com um sal por credencial (`evalByCredential`). Sem a lembrança, vale a lista inteira, como antes.
- **Mensagens**: leitor fechado ou digital não achada deixou de ser silêncio; digital lida que não abre o cofre vira `DIGITAL_NAO_ABRE`, com a instrução de tirar e ativar de novo (antes saía "Palavra-passe errada" na página de entrada).
- Digital cadastrada antes desta versão e que não abre: abrir com a palavra-passe, **Tirar** e **Ativar** de novo naquele aparelho.

#### "Meu cofre" com CPF e a vaga `cofre` (v1.9.3)

Pedido do dono em 24/11/2026: os funcionários da Sul Alimentos entram com **CPF + CPF + Google Authenticator**, e a tela "Meu cofre" dizia "E-mail" (e o campo, do tipo e-mail, nem deixava digitar um CPF).

- **Tela** (`apps/ui/src/pages/MeuCofrePage.vue`): o campo é **CPF ou e-mail**. CPF digitado com pontos e traço vira só dígitos (na senha também, quando são 11 dígitos); e-mail vai em minúsculas.
- **Aparelho**: conta de CPF só entra dizendo de que aparelho vem. A tela manda o id deste navegador (`apps/ui/src/features/aparelho.ts`, guardado em `hub_aparelho_id`) e a marca `cofre: true` no `POST /auth/login`.
- **Vaga `cofre`** (`db/019_aparelho_cofre.sql`, quarta vaga de `usuarios_aparelho`): a tela do hub mora noutro endereço que o app da pessoa e guarda outro id de aparelho — sem vaga própria o hub a via como um segundo celular e recusava (`APARELHO_EM_USO`). A vaga só é dada quando o pedido traz a marca **e** o cabeçalho `Origin` é o do próprio hub (`UI_PUBLIC_URL`), que página de outro endereço não consegue forjar; em qualquer outro caso a marca é ignorada e vale a regra de sempre (celular ou computador). É de um aparelho só e passa para outro depois de 12 h parada, como a do computador. No painel aparece como "Cofre do LoginHUB" (🔐) e sai pelo **Liberar**.
- **Sul Alimentos com o cofre liberado**: `aplicativos.cofre_liberado = true` no app 2. Cada funcionário cria o próprio cofre, com a palavra-passe dele; o dono do cofre é a pessoa (hash do CPF ou do e-mail).
- Conta sem Google Authenticator configurado não entra por aqui: configura primeiro no app dela.

#### Cofre compartilhado entre contas (26/11/2026, `db/022`)

Pedido do dono: compartilhar um cofre (senhas) com outra conta do LoginHUB **sem deixar de ser de ponta a ponta**. Continua valendo o que vale para todo o cofre: o servidor só guarda texto cifrado e chaves públicas; quem cifra e decifra é o navegador.

**Modelo**

| Peça | Como é |
|---|---|
| Par X25519 por conta | `cofre_chaves_pessoa`: chave pública em claro, privada cifrada com a **chave da conta** (envelope `v1.`, dado associado `pessoa:<dono>`). Nasce no navegador na primeira vez que a conta abre o cofre depois desta versão (conta antiga ganha o par ao abrir). O servidor nunca vê a privada. **A pública é sempre derivada da privada decifrada** (JWK `x`) e vai no dado associado (`pessoa:<dono>:<pública>`): se o servidor trocar a pública da conta, o par não abre / `PAR_ADULTERADO` e o código de verificação não é anulado. Par antigo (dado `pessoa:<dono>`) abre, é conferido e regravado com o dado novo (`PUT /cofre/pessoa` aceita regravar a privada da MESMA pública) |
| Compartilhar | O dono decifra a chave do cofre no navegador e a **sela** para a chave pública do convidado: X25519 efêmero → HKDF-SHA256 (etiqueta `loginhub-cofre-membro-x1`, própria: um selo de máquina do CLI nunca abre como selo de membro) → XChaCha20-Poly1305, `x1.<efêmera>.<nonce>.<cifra>`, dado associado `cofre-membro-x1:<cofre>:<dono>:<membro>`. O selo leva a chave, o **dono**, o nome, o ícone e a cor do cofre, e uma **tag de remetente**: HMAC de `cofre|membro|dono|chave` com a chave do **DH estático** entre a privada do dono e a pública do membro (o membro refaz com a própria privada e a pública do dono). O servidor não a produz, então não forja "cofre compartilhado por fulano"; selo cuja tag não confere aparece como "Não foi possível verificar" e **não abre**. O membro vê o **código de verificação do dono** no cofre compartilhado e o navegador o **fixa na primeira abertura** (TOFU, `localStorage`, por conta que recebe e dono): se mudar, o cofre não abre e a tela avisa em destaque ("Confiar no código novo" só depois de conferir por outro canal). Os itens seguem cifrados com a MESMA chave do cofre |
| Papéis | `leitura` ou `escrita`. **Só o dono** gerencia membros, renomeia e apaga o cofre. `escrita` cria, edita e apaga itens; `leitura` só lê — **o servidor recusa** a escrita (403 `SEM_PERMISSAO`), não só a tela |
| Convidar | Pelo **e-mail exato** de outra conta que já tenha aberto o cofre. `GET /cofre/pessoas?email=` devolve `{ dono, chave_publica }`; "não existe", "não tem cofre" e "e-mail inválido" respondem o MESMO 404 (ninguém enumera contas), com dois rate limits independentes: por **dono** (30 a cada 10 min, não depende de cabeçalho) e por **IP** (60 a cada 10 min) |
| Código de verificação | Antes de selar, a tela mostra o código da chave pública do convidado (sha256 → 5 grupos de 4 letras, `codigoDaChave`) e o dono o confere com a pessoa **por outro canal**: o servidor poderia entregar uma chave que não é dela. A própria pessoa vê o código dela na mesma folha. O servidor só aceita selar para a chave pública **atual** do convidado |
| Prova do membro | Além do pedido: `cofre_membros.chave_publica` (a chave a que o selo foi feito) e `prova` (HMAC, com a chave da conta do dono do cofre, de cofre + membro + chave pública). Ao selar de novo ou girar a chave, o navegador do dono confere a prova (`MEMBRO_ADULTERADO` se o servidor trocou a chave de alguém) |
| Tirar alguém | **Girar a chave**: o navegador do dono gera chave nova, recifra o registro do cofre e TODOS os itens e sela de novo para quem fica, e manda tudo em `POST /cofre/cofres/:id/girar-chave`. O servidor aplica **numa transação** e confere que os itens enviados são exatamente os do cofre (id e `atualizado_em`) e que os membros são exatamente os que ficam; senão 409 `CONFLITO` e nada muda |
| Sair | `DELETE /cofre/cofres/:id/membros/eu`: o membro perde só o próprio acesso, sem girar a chave |
| Quem lê | `GET /cofre` passa a trazer `pessoa` (o par da conta), `membros` (quem abre os cofres DESTA conta, com o e-mail para mostrar) e `compartilhados` (cofres de outras contas: id, dono, `dono_nome`, papel, selo e itens) |

**Rotas novas** (todas em `/cofre/*`, atrás do `cofreAuth`; a **máquina do CLI é recusada em todas**, e o `GET /cofre` dela não traz nada de compartilhamento):

| Rota | Quem pode |
|---|---|
| `PUT /cofre/pessoa` | a própria conta, uma vez (409 se já existe) |
| `GET /cofre/pessoas?email=` | qualquer conta com cofre (rate limit) |
| `POST /cofre/cofres/:id/membros` | só o **dono** do cofre |
| `PUT /cofre/cofres/:id/membros/:membro` | só o **dono** (muda o papel; com `chave_selada` refaz o selo, ex.: o cofre foi renomeado) |
| `DELETE /cofre/cofres/:id/membros/:membro` | só o **dono** (corta o acesso sem girar a chave; a tela usa `girar-chave` com `remover`) |
| `DELETE /cofre/cofres/:id/membros/eu` | o próprio **membro** |
| `POST /cofre/cofres/:id/girar-chave` | só o **dono** |
| `PUT|DELETE /cofre/itens/:id` | dono ou membro `escrita`; `leitura` → 403. Escrita de item: checagem e gravação numa **transação com `SELECT … FOR SHARE`** no cofre (o giro usa `FOR UPDATE`: nunca se cruzam). Membro manda o `selo` e a `geracao` (`db/023`, sobe a cada giro); o dono manda a `geracao`, obrigatória quando o cofre tem membros; velha → 409 `CHAVE_GIRADA` e a tela baixa o estado novo. Mover item de um cofre compartilhado exige o mesmo (`origem_selo`, `origem_geracao`) na ORIGEM. Máquina do CLI: caminho antigo, sem geração |
| `PUT|DELETE /cofre/cofres/:id` | só o **dono** (membro: 403; quem não tem nada com o cofre: 404) |

**Na tela**: botão **Compartilhar** no cofre (e no menu ⋮ da lista) abre a folha `CofreCompartilhar.vue` (e-mail, papel, código de verificação, lista de pessoas com papel e **Tirar**, "Trocar a chave do cofre", o seu código). Os cofres de outras contas aparecem no grupo **Compartilhados comigo**, com o selo do papel e "Sair do cofre"; item de cofre só de leitura tem editar/apagar desligados e o selo "compartilhado · somente leitura". Código no navegador: `apps/ui/src/features/cofre/compartilhar.ts` (selar/abrir, código, prova, giro) e `useCofre.ts`.

**Limites que valem ser sabidos**

- **Quem já copiou uma senha antes continua com ela.** Tirar alguém impede que leia o que for gravado depois e recifra tudo, mas não desfaz o que ele já viu: troque as senhas sensíveis.
- **Máquina do CLI com alcance por cofre**: o selo dela guarda a chave do cofre que vale **hoje**. Depois de girar a chave de um cofre, aprove de novo o alcance dessa máquina (`CofreAparelhos` → Cofres). Máquina com a conta inteira não é afetada (lê a chave nova pelo registro do cofre).
- **Aba velha do dono**: o giro compara `atualizado_em` dos itens; item mexido no meio faz o servidor recusar (`CONFLITO`) e a tela pede para sincronizar. Um membro `escrita` com a chave velha é recusado por `CHAVE_GIRADA`, nunca grava item ilegível.
- O selo carrega nome, ícone e cor, **não a imagem** do cofre (a miniatura pode ter até 28 KB): quem recebe vê o ícone.
- **Sem aceite de convite (por ora)**: o cofre cai na conta do convidado na hora. Mitigação: teto de **50 cofres compartilhados por conta** e de **1000 itens por cofre compartilhado** (convite recusado com mensagem clara; cofre com membros não cresce além do teto). "Aceite do convite" (convite pendente que o convidado aprova) fica como evolução.
- **Só o giro revoga de verdade.** `DELETE …/membros/:membro` (dono) e `DELETE …/membros/eu` (sair) cortam o acesso dali em diante, mas a pessoa já viu a chave do cofre: quem sai sozinho continua capaz de ler o que copiou e, se ainda alcançar o banco/rede, a chave antiga. Depois que um membro sai, o dono deve **Trocar a chave do cofre**. A tela do dono não avisa isso automaticamente (o servidor não guarda quem saiu); fica documentado.
- Convidar não passa por política de organização: qualquer conta com cofre (master, admin de organização, usuário de app com `cofre_liberado`) compartilha.
- O hub-pass **não** gerencia membros nem abre cofre compartilhado; o comportamento dele não mudou.

**Subir**: `db/022_cofre_compartilhado.sql` (duas tabelas) e `db/023_cofre_geracao.sql` (`cofre_cofres.geracao`), à mão e idempotentes. Sem a 023 o serviço detecta que a coluna não existe e segue sem a checagem de geração (o selo do membro continua valendo); a `geracao` fica numa definição Drizzle à parte (`cofreGeracao`) para não entrar nos INSERTs do cofre. Enquanto ela não rodar, a API continua funcionando — `GET /cofre` sai sem `pessoa`/`membros`/`compartilhados` (erro `42P01` tratado) e a tela não oferece compartilhar. **Testes**: `npx tsx scripts/teste-cofre-cripto.ts` (cripto: selar/abrir, dado associado, código, prova, girar chave) e `scripts/teste-cofre-compartilhado.ts` (serviço contra um Postgres **descartável**: papéis em cada operação, 404 igual, giro transacional, cascade).

---

#### Cartões e documentos no cofre (28/11/2026, `db/026`)

Pedido do dono: botões **Adicionar cartão** e **Adicionar documento** para guardar cartões bancários, CNH, RG, CPF e
outros documentos. Plano e prévia: `docs/plano-cartoes-documentos-cofre.md`.

- **Tipo dentro do item cifrado.** O `ItemCofre` ganhou `tipo` (`login` quando ausente), `cartao` e `documento`; o
  servidor não sabe nem o tipo do item. O botão **+ Item** virou o menu Login · Cartão · Documento. Os campos de login
  ficam vazios nos dois tipos novos (o `hub-pass` e a busca continuam enxergando título).
- **Cartão**: número (Luhn), bandeira pelo BIN, titular, validade, banco. **CVV e PIN só se a pessoa desligar "Não
  salvar CVV e PIN"** (ligado por padrão); a lista mostra `bandeira •••• final`.
- **Documento**: CNH, RG, CPF (dígitos verificadores), passaporte e outro, com aviso local de vencimento (90 dias).
- **Anexos** (foto ou PDF, até 10 MB, até 10 por item): cifrados no navegador com uma File Key por arquivo
  (`anexosCripto.ts`: `[1][nonce 24][XChaCha20-Poly1305]`, dado associado `anexo:<item>:<anexo>`). A chave, o nome e o
  tipo ficam no JSON cifrado do item; o servidor guarda só bytes em `cofre_anexos` (`CofreAnexoService`). Foto vai
  redesenhada no canvas (sem EXIF/GPS). Rotas `PUT/GET/DELETE /cofre/anexos/:id` (corpo binário só nelas, `express.raw`),
  com limite de taxa por dono, cota de 500 MiB por **dono do cofre** e `Cache-Control: no-store` + `nosniff`.
- **Ordem de gravação**: o navegador sobe os blobs ANTES do item (`item_id` sem chave estrangeira) e o `PUT /cofre/itens/:id`
  leva `anexos: [ids]`; o servidor liga, na mesma transação, os que o item cita e apaga os que saíram da lista. Sem
  `anexos` no corpo (cliente antigo, CLI) os anexos não mudam. Blob que nenhum item citou em 24 h é apagado no próximo
  upload daquele cofre. Mover o item de cofre leva os anexos; girar a chave do cofre não regrava blobs.
- **Revelar e copiar** (`revelar.ts`, `PresencaSheet.vue`): pedem digital (passkey PRF) ou palavra-passe de novo; vale 60 s e
  some ao trancar o cofre ou esconder a aba; o valor se esconde em 20 s; a cópia some da área de transferência em 30 s;
  CVV e PIN nunca vão para a área de transferência. Arquivo abre em memória (Blob URL, fecha em 60 s).
- **CLI**: `hub-pass item view` de cartão/documento mostra só o mascarado; número, CVV e PIN só com `--field`
  (`numero|cvv|pin|validade|titular…`); `hub-pass item anexo --vault V --item T --n 1 --out ARQ` grava o arquivo em claro
  com permissão 600. Criar cartão pelo CLI ficou de fora de propósito (o número iria na linha de comando).
- **Testes**: `scripts/teste-cofre-anexos.ts` (Postgres descartável; papéis, cota, faxina, mover, cascade) e
  `scripts/teste-cofre-tipos.ts` (validações, cifra dos anexos, nada em claro no que vai ao servidor).
- **Revisão de segurança (28/11/2026)** e o que ela mudou: o acesso ao cofre é conferido ANTES de ler o corpo do upload
  (`preEnviarAnexo`, 413 acima de 10 MiB); o blob só é lido do banco depois do acesso; o `item_id` tem de estar no mesmo
  cofre do anexo; o DELETE avulso só apaga blob ainda não ligado; a faxina de 24 h vale para todos os cofres do dono; o
  `AnexoRef` que vem do item é validado (uuid, mime, sha, chave) e o conteúdo é conferido pelos primeiros bytes antes de
  abrir; a versão do blob entra no dado associado (`anexo:v1:…`); a limpeza da área de transferência fica pendente e
  repete quando a aba volta ao foco; o CLI grava com `wx` (ou temporário + rename com `--force`).
- **Limites conhecidos**: a confirmação por digital/palavra-passe é da interface; o `hub-pass` entrega número, CVV, PIN e
  arquivos a qualquer máquina aprovada, sem pedir presença (aprove só máquinas suas, e por cofre). A cota de 500 MiB é do
  DONO do cofre: quem tem escrita num cofre compartilhado gasta a cota dele. A cota é conferida sem trava (envios paralelos
  podem passar um pouco do teto). O tamanho do arquivo é visível ao servidor (sem preenchimento).
- **O que não protege**: dispositivo comprometido, extensão maliciosa e phishing veem o dado depois de aberto; o navegador não
  deixa bloquear captura de tela. Cofre compartilhado mostra o item a todos os membros (a tela avisa).

#### Envio de senha por link com validade (01/12/2026, `db/028`)

Botão **Compartilhar** no item de login do cofre (o de cada cliente em `/meu-cofre` e o do dono em `/cofre`, que usam a mesma `CofrePage`):
gera um link com **usuário, senha e site** que vale **30 minutos, 24 horas, 7 dias ou uma única visualização** (se ninguém abrir, o de
uso único vence em 7 dias). Quem recebe abre `https://loginhub.astralwavelabel.com/e/<id>#<chave>` sem conta e sem instalar nada.

- **Cifra no navegador** (`features/cofre/envio.ts`, mesma XChaCha20-Poly1305 do cofre): chave aleatória de 256 bits que vive **só no
  fragmento `#` do link** (o navegador nunca o envia ao servidor). O servidor guarda `cofre_envios.cifra` (`v1.<nonce>.<cifra>`, dado
  associado `cofre-envio:<id>`), a validade e o contador: não lê o conteúdo, nem com o banco na mão. Nada de 2FA, notas ou anexos no link.
- **Abrir é um clique (POST `/api/cofre/envios/:id/abrir`, público)**, não o carregamento da página: pré-visualização de WhatsApp/Telegram
  e antivírus não gastam o link de uso único. O UPDATE é atômico (`FOR UPDATE` + condição `aberturas = 0`): com 4 aberturas simultâneas só 1
  leva a cifra, e a cifra é **apagada** do banco no uso, na revogação e quando vence (a linha fica 7 dias como histórico).
- **Tudo que nega responde o mesmo 404** (vencido, revogado, já usado, inexistente): não dá para saber se o link existiu. Limite por IP
  (40 aberturas / 10 min) e por dono (30 / min para criar, listar e revogar). Máximo de 200 links ativos por dono.
- **Quem cria**: qualquer um que leia o item (dono, membro do cofre, também só leitura; máquina do CLI só nos cofres dela). Quem criou e o
  dono do cofre listam e revogam; o link completo **não é guardado** (a chave só existe nele): depois de gerado só dá para ver o estado e
  revogar, por isso a tela manda copiar na hora.
- **Rotas** (`/api/cofre/…`): `POST /envios`, `GET /envios?item=`, `DELETE /envios/:id` (atrás do `cofreAuth`) e `POST /envios/:id/abrir` (público).
  Código: `CofreEnvioService`, `controllers/cofreEnvio.ts`, `CofreEnviar.vue` (folha) e `pages/EnvioPage.vue` (`/e/:id`).
- Mexeu no `envio.ts` → `npx tsx scripts/teste-cofre-envio.ts`.

## 🔑 Sessão master e a master key

O painel do hub tem uma credencial só: a `MASTER_API_KEY`. Ela **não** muda de
valor nem de dono — o que mudou em 29/08/2026 foi o caminho que ela percorre.

### Como era, e por que precisou mudar

O `.env` tinha duas linhas com o mesmo valor: `MASTER_API_KEY` (lida pela API) e
`VITE_MASTER_KEY` (lida pela UI). A segunda é o problema: **o prefixo `VITE_` é
exatamente o mecanismo pelo qual o Vite publica uma variável no bundle**. A
chave era servida dentro de `import.meta.env` em todo módulo que o dev server
entregava — legível por qualquer visitante da página, sem autenticar, e valendo
como `x-api-key` em todas as rotas `/admin/*`.

O `.env` protege contra o git. Não protege contra o navegador; para isso o que
vale é o prefixo da variável.

### Como é agora

```
você digita a master key  ──▶  POST /auth/login (master@infra.local)
                                        │  o SERVIDOR compara com MASTER_API_KEY
                                        ▼
                          JWT master { sub:0, role:admin, mk }  ──▶  localStorage
                                        │
                                        ▼
                     adminMiddleware aceita o Bearer  ──▶  /admin/*
```

A chave sobe uma vez, no login, e nunca volta ao navegador. O que fica no
cliente é a sessão.

O `adminMiddleware` (`packages/middlewares/src/index.ts`) passou a aceitar duas
credenciais, e a distinção entre elas é o ponto:

| Credencial | Quem usa | Continua igual? |
|---|---|---|
| `x-api-key: <MASTER_API_KEY>` | servidor-a-servidor: convite de vendedor da Sul Alimentos, bot, scripts, `curl` do operador | **sim, intocado** |
| `Authorization: Bearer <sessão master>` | o painel | novo |

A sessão master é reconhecida pelo **conjunto** — `sub` 0, e-mail do master,
`role: admin`, claim `mk` conferindo e nenhuma claim `action`. Um JWT de usuário
comum com `role: "admin"` (que existe: é o admin *do app dele*) não abre nada
aqui.

### A claim `mk` — o piso de sessão que o master não tinha

`mk` é a impressão digital da `MASTER_API_KEY` (`masterKeyFingerprint`, em
`@loginhub/schema`, o mesmo `sha256(...).slice(0,16)` do `pwf` do magic link).

Ela existe porque o master é a única conta **sem linha em `usuarios`** e, por
consequência, sem `usuarios_2fa.sessoes_validas_desde` — o piso que faz "ativar
2FA" derrubar sessões já emitidas. Sem `mk`, uma sessão master emitida antes da
troca da chave continuaria válida depois dela, e rotacionar não derrubaria
ninguém.

Com ela: **trocar a `MASTER_API_KEY` invalida na hora toda sessão master**, no
`adminMiddleware` e no `/auth/refresh`. É o botão de revogação do master.

### Por que você não desloga

`/auth/refresh` ganhou um ramo master, antes das consultas ao banco: ele pula a
revalidação em `usuarios` (onde o master não está, e onde antes dava
`USUARIO_INVALIDO`) e reemite a sessão desde que `mk` continue batendo. O
interceptor do `@loginhub/api-client` já renova em qualquer 401 e repete a
request — então a aba se mantém logada sozinha, sem a chave estar no navegador.

Isso só funciona porque o `adminMiddleware` responde **401 `TOKEN_EXPIRADO`**
quando a sessão master está assinada certo mas vencida. Até 23/09/2026 ele
respondia 403 para qualquer falha do JWT, o interceptor não reagia a 403, e o
painel aberto há mais de 24 h "perdia a conexão" (`GET /api/admin/apps 403` no
log do nginx, nenhum `/auth/refresh` vindo do painel). Token com assinatura
inválida continua no 403 comum — o `jsonwebtoken` confere a assinatura antes da
validade, então só sessão legítima chega ao 401.

TTL de 24 h + 7 dias de graça sobre token expirado: uma aba usada ao menos uma
vez a cada oito dias nunca pede a chave de novo.

### Ao mexer nisto

- **Nunca crie variável `VITE_*` com segredo.** Não é convenção de nome, é
  publicação. Hoje só existem `VITE_API_URL`, `VITE_APP_VERSION`,
  `VITE_APP_BUILD_DATE` e a opcional `VITE_SUL_ALIMENTOS_API_URL` — todas
  públicas por natureza.
- **`masterKeyFingerprint` tem um dono só** (`@loginhub/schema`). Quem assina
  (`services`) e quem confere (`middlewares`) precisam calcular a mesma coisa;
  duas cópias que divirjam derrubam todas as sessões master de uma vez.
- **`master@infra.local` está na lista de e-mails reservados** que o
  `authApi.login` recusa. É por isso que o painel usa `authApi.loginMaster()`,
  função separada — e é essa recusa que impede alguém de tentar o master pelo
  caminho de usuário comum.

---

## 🔒 Segurança Aplicada

- **Criptografia de Senhas**: Bcrypt com salt rounds = 10.
- **Tokens Temporais**: JWT com validade de 24 horas para sessão e 24 horas para Magic Links.
- **Proteção de Magic Links**: Uso único garantido pelo claim `pwf` (impressão digital do `senha_hash` na emissão) — o link se autoinvalida assim que a senha muda. Tokens sem `pwf` são recusados.
- **Senhas Placeholder**: contas criadas por convite e contas resetadas recebem um valor de `crypto.randomBytes(32)` até o usuário definir a própria senha.
- **2FA (TOTP)**: secret cifrado em AES-256-GCM (nunca em claro), replay bloqueado por `ultimo_step`, códigos de recuperação em HMAC-SHA256, rate limit por conta e corte de sessões na ativação.
- **TOTP sem dependência externa**: RFC 6238 sobre `crypto` nativo, validado contra os 6 vetores de teste oficiais da RFC (inclusive `T=20000000000`, que exige contador de 64 bits).
- **Body Limit**: Express configurado com `5mb` para suportar upload de logos base64 otimizadas.
- **Proteção HTTP**: Middlewares `helmet()` e CORS configurados.
- **Lista negra do login (28/10/2026)**: por app, 3 senhas (ou códigos 2FA) erradas do mesmo IP bloqueiam o IP (eram 5 até 04/11/2026); 10 erros na mesma conta em 1 h, de qualquer IP, bloqueiam a conta. Bloqueio não expira: sai só por `POST /admin/bloqueios/:id/liberar` (o app dono lista com `GET /admin/apps/:id/bloqueios` e libera pelo painel dele). Resposta de quem está barrado: `423 ACESSO_BLOQUEADO`, sem dizer se a conta existe. O IP real vem do `cf-connecting-ip` do Cloudflare (`ipDoCliente`); a contagem zera no acerto e depois de 1 h parada. Quando um bloqueio nasce o hub avisa o app por webhook (`LOGIN_BLOQUEIO_WEBHOOKS="2=https://…;3=https://…"`, chave em `x-api-key` = `LOGIN_BLOQUEIO_WEBHOOK_KEY`). Tabela `login_bloqueios` (`db/006_login_bloqueios.sql`), código em `packages/services/src/BloqueioService.ts`. O `rateLimitLogin` (10 por conta/15 min) continua por cima, como freio de ritmo.

---

<div align="center">

**Desenvolvido com excelência pela Astral Wave Label** ⚡

</div>
