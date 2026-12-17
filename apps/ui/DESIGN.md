---
version: alpha
name: LoginHUB
description: Cofre de senhas e central de login no padrão iOS (Apple HIG). Cor por papel, escala tipográfica oficial do iOS, alvo de toque de 44 pt e um único acento azul de alto contraste.

# Fonte da verdade: apps/ui/src/index.css (variáveis) e apps/ui/tailwind.config.js (nomes de classe).
# Tema claro abaixo. As cores com transparência no código (label-2, label-3, separator, fill,
# accent-tinted) estão como hex já misturado sobre o fundo branco, para o lint calcular contraste.
# O tema escuro está nas chaves dark-* (são as mesmas variáveis dentro de `.dark`).
colors:
  primary: "#0071E3"            # --acento (azul de alto contraste da Apple; o padrão #007AFF reprova 4,5:1)
  on-primary: "#FFFFFF"
  label: "#000000"              # --label-1
  label-secondary: "#6B6B70"    # --label-2 = rgb(60 60 67 / 0.76) sobre branco
  label-tertiary: "#B9B9BB"     # --label-3 = rgb(60 60 67 / 0.36); só placeholder e decoração, nunca texto que precise ser lido
  separator: "#D4D4D6"          # --separador = rgb(60 60 67 / 0.22); só linha, nunca texto
  canvas: "#F2F2F7"             # --fundo-1 (tela)
  surface: "#FFFFFF"            # --fundo-2 (célula/cartão)
  surface-2: "#F2F2F7"          # --fundo-3 (dentro da célula)
  fill: "#E9E9EB"               # --fill-1 = rgb(120 120 128 / 0.16) (botão cinza, segmented)
  fill-2: "#F1F1F2"             # --fill-2 = rgb(118 118 128 / 0.10) (campo de texto)
  accent-tinted: "#D9EAFB"      # accent/15 sobre branco (botão tinted)
  success: "#248A3D"            # --sucesso
  warning: "#C93400"            # --alerta
  danger: "#D70015"             # --erro
  danger-tinted: "#FBE6E8"      # danger/10 sobre branco
  indigo: "#3634A3"             # --indigo
  dark-primary: "#0A84FF"
  dark-label: "#FFFFFF"
  dark-label-secondary: "#A5A5AC"   # rgb(235 235 245 / 0.66) sobre #1C1C1E
  dark-canvas: "#000000"
  dark-surface: "#1C1C1E"
  dark-surface-2: "#2C2C2E"
  dark-separator: "#404044"
  dark-success: "#30D158"
  dark-warning: "#FF9F0A"
  dark-danger: "#FF453A"
  dark-indigo: "#7D7AFF"

typography:
  large-title:
    fontFamily: SF Pro Text
    fontSize: 34px
    fontWeight: 700
    lineHeight: 41px
    letterSpacing: "0.011em"
  title-1:
    fontFamily: SF Pro Text
    fontSize: 28px
    fontWeight: 700
    lineHeight: 34px
    letterSpacing: "0.013em"
  title-2:
    fontFamily: SF Pro Text
    fontSize: 22px
    fontWeight: 700
    lineHeight: 28px
    letterSpacing: "-0.012em"
  title-3:
    fontFamily: SF Pro Text
    fontSize: 20px
    fontWeight: 600
    lineHeight: 25px
    letterSpacing: "-0.022em"
  headline:
    fontFamily: SF Pro Text
    fontSize: 17px
    fontWeight: 600
    lineHeight: 22px
    letterSpacing: "-0.025em"
  body:
    fontFamily: SF Pro Text
    fontSize: 17px
    fontWeight: 400
    lineHeight: 22px
    letterSpacing: "-0.025em"
  callout:
    fontFamily: SF Pro Text
    fontSize: 16px
    fontWeight: 400
    lineHeight: 21px
    letterSpacing: "-0.02em"
  subhead:
    fontFamily: SF Pro Text
    fontSize: 15px
    fontWeight: 400
    lineHeight: 20px
    letterSpacing: "-0.015em"
  footnote:
    fontFamily: SF Pro Text
    fontSize: 13px
    fontWeight: 400
    lineHeight: 18px
    letterSpacing: "-0.005em"
  caption-1:
    fontFamily: SF Pro Text
    fontSize: 12px
    fontWeight: 400
    lineHeight: 16px
  caption-2:
    fontFamily: SF Pro Text
    fontSize: 11px
    fontWeight: 400
    lineHeight: 13px
    letterSpacing: "0.006em"
  mono:
    fontFamily: SF Mono
    fontSize: 17px
    fontWeight: 400
    lineHeight: 22px

rounded:
  sm: 10px        # rounded-celula (célula agrupada)
  md: 12px        # rounded-controle (campo, botão regular)
  lg: 14px        # botão large (no código é o arbitrário rounded-[14px], sem token no tailwind.config)
  xl: 20px        # rounded-folha (sheet)
  full: 9999px    # botão small, botão só-ícone, badge

spacing:
  xs: 4px
  sm: 8px
  md: 16px        # gutter do celular
  lg: 24px
  xl: 32px
  touch: 44px     # alvo mínimo (HIG)
  auth-max: 420px # largura da tela de login (AuthShell)
  page-max: 1200px

components:
  button-filled:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    typography: "{typography.headline}"
    rounded: "{rounded.md}"
    height: 44px
    padding: 16px
  button-tinted:
    backgroundColor: "{colors.accent-tinted}"
    textColor: "{colors.primary}"
    typography: "{typography.headline}"
    rounded: "{rounded.md}"
    height: 44px
  button-gray:
    backgroundColor: "{colors.fill}"
    textColor: "{colors.label}"
    typography: "{typography.headline}"
    rounded: "{rounded.md}"
    height: 44px
  button-plain:
    backgroundColor: "{colors.surface}"   # no código é bg-transparent; aqui vale o fundo onde ele costuma ficar, para o lint medir contraste
    textColor: "{colors.primary}"
    typography: "{typography.headline}"
    rounded: "{rounded.md}"
    height: 44px
  button-destructive:
    backgroundColor: "{colors.danger}"
    textColor: "{colors.on-primary}"
    typography: "{typography.headline}"
    rounded: "{rounded.md}"
    height: 44px
  button-destructive-tinted:
    backgroundColor: "{colors.danger-tinted}"
    textColor: "{colors.danger}"
    typography: "{typography.headline}"
    rounded: "{rounded.md}"
    height: 44px
  button-icon:
    backgroundColor: "{colors.primary}"   # só-ícone herda o fundo da variante (padrão filled); a forma é que muda
    textColor: "{colors.on-primary}"
    rounded: "{rounded.full}"
    size: 44px
  button-small:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    typography: "{typography.subhead}"
    rounded: "{rounded.full}"
    height: 36px
  text-field:
    backgroundColor: "{colors.fill-2}"
    textColor: "{colors.label}"
    typography: "{typography.body}"
    rounded: "{rounded.md}"
    height: 44px
    padding: 16px
  text-field-label:
    backgroundColor: "{colors.canvas}"
    textColor: "{colors.label-secondary}"
    typography: "{typography.footnote}"
  cell:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.label}"
    typography: "{typography.body}"
    rounded: "{rounded.sm}"
    height: 44px
  cell-secondary-text:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.label-secondary}"
    typography: "{typography.subhead}"
  sheet:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.label}"
    rounded: "{rounded.xl}"
  badge-success:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.success}"
    typography: "{typography.caption-1}"
    rounded: "{rounded.full}"
  badge-warning:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.warning}"
    typography: "{typography.caption-1}"
    rounded: "{rounded.full}"
  badge-indigo:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.indigo}"
    typography: "{typography.caption-1}"
    rounded: "{rounded.full}"
  dark-button-filled:
    backgroundColor: "{colors.dark-primary}"
    textColor: "{colors.dark-label}"
    rounded: "{rounded.md}"
    height: 44px
  dark-cell:
    backgroundColor: "{colors.dark-surface}"
    textColor: "{colors.dark-label}"
    rounded: "{rounded.sm}"
  dark-cell-secondary-text:
    backgroundColor: "{colors.dark-surface}"
    textColor: "{colors.dark-label-secondary}"
  dark-screen:
    backgroundColor: "{colors.dark-canvas}"
    textColor: "{colors.dark-label}"
  dark-surface-inner:
    backgroundColor: "{colors.dark-surface-2}"
    textColor: "{colors.dark-label}"
  dark-badge-success:
    backgroundColor: "{colors.dark-surface}"
    textColor: "{colors.dark-success}"
  dark-badge-warning:
    backgroundColor: "{colors.dark-surface}"
    textColor: "{colors.dark-warning}"
  dark-badge-danger:
    backgroundColor: "{colors.dark-surface}"
    textColor: "{colors.dark-danger}"
  dark-badge-indigo:
    backgroundColor: "{colors.dark-surface}"
    textColor: "{colors.dark-indigo}"
---

## Overview

O LoginHUB é um cofre de senhas e uma central de login (PWA instalável no iPhone e no Mac). A interface segue a **Apple HIG**: parece um app nativo do iOS, com telas agrupadas (fundo cinza-claro, células brancas), uma única cor de destaque azul e a escala tipográfica oficial do iOS. A sensação certa é de **confiança e calma**: pouca cor, nada piscando, o conteúdo sensível sempre legível.

Este arquivo descreve o que **já existe** no código. Os valores mandam em `src/index.css` (variáveis CSS) e `tailwind.config.js` (nomes de classe). Mudou o código, atualize aqui no mesmo commit.

## Colors

**Cor por papel, nunca por tom.** Use só as classes de papel: `text-label`, `text-label-2`, `text-label-3`, `bg-canvas`, `bg-surface`, `bg-surface-2`, `bg-fill`, `bg-fill-2`, `border-separator`, `accent`, `success`, `warning`, `danger`, `indigo`. Nunca `#hex` solto nem `text-gray-500`.

- **Primary / accent (#0071E3):** ação principal, link, seleção, foco (anel de 3 px a 55%). No tema claro é a variante de **alto contraste** da Apple: o `#007AFF` padrão fica abaixo de 4,5:1 em texto de 17 px. O mesmo vale para sucesso, alerta e erro.
- **Label (preto / 76% / 36%):** texto primário, secundário e terciário. O terciário (`label-3`) é só placeholder e decoração.
- **Separator:** só linha (0,5 px em tela retina), nunca texto.
- **Danger (#D70015):** apagar, bloquear, revogar. Ação destrutiva nunca usa a cor de destaque.
- **Tema:** o padrão segue o sistema (`prefers-color-scheme`). O usuário pode fixar claro, escuro ou "colorido" (cor de destaque própria) em `useTema.ts`; a classe `dark` entra no `<html>` antes do primeiro desenho. Há também variante `prefers-contrast: more` que escurece `label-2` e o separador.
- **Escuro:** fundo preto puro, células `#1C1C1E`, acento `#0A84FF` (chaves `dark-*`).

## Typography

Uma pilha só (`font-sans`): SF Pro Text / `-apple-system` no Apple, Inter e `system-ui` nos outros; títulos usam a mesma pilha com peso maior. O Safari troca para a ótica Display sozinho nos tamanhos grandes, com a `LoginHUB Nerd` (JetBrains Mono Nerd Font, OFL) presa por `unicode-range` só aos caracteres `< = >` e aos ícones da Nerd Font: é ela que transforma `=>` em seta (`font-feature-settings: 'calt' 1`).

- Escala **iOS Large**: Large Title 34, Title 1 28, Title 2 22, Title 3 20, Headline/Body **17**, Callout 16, Subhead 15, Footnote 13, Caption 12 e 11. Body é 17, não 14.
- **Senha, usuário e código 2FA** sempre em `font-mono` **sem ligadura** (`font-variant-ligatures: none`): um `=>` numa senha tem de aparecer como dois caracteres.
- Campo de texto nunca abaixo de 16 px (o iOS dá zoom).

## Layout

- Celular primeiro, testado em **390×844**; o desktop de referência é **1440** e não pode mudar quando se mexe no celular.
- Gutter de 16 px no celular, grade de 8. Login e cadastro em coluna de **420 px** (`AuthShell`), páginas internas até **1200 px**.
- `overflow-x: hidden` no `body`: tabela larga nunca pode gerar rolagem horizontal da página.
- Área segura: rodapé com `.pb-seguro` (`env(safe-area-inset-bottom)`).
- Lista longa (cofres) com `.rolagem-visivel`: a barra fica à vista para mostrar que há mais embaixo.

## Elevation & Depth

- Plano por padrão: células sobre o fundo agrupado, sem sombra.
- **Material translúcido** (`.material`: fundo 78% + `blur(20px) saturate(180%)`) só em barra fixa e folha flutuante.
- Sombras nomeadas: `shadow-folha` (sheet) e `shadow-flutuante` (menu, popover). Exceção atual: o hover do item do cofre tem sombra azul própria (ver Pendências).
- O anel de foco não é elevação: é contorno, sem sombra.

## Shapes

- Célula agrupada 10 px (`rounded-celula`), campo e botão 12 px (`rounded-controle`), botão large 14 px, sheet 20 px (`rounded-folha`).
- Pílula (`rounded-full`) só para botão small, botão só-ícone e badge.
- Cantos aninhados concêntricos: raio de dentro = raio de fora − padding.

## Components

- **UiButton:** `filled` (uma por tela), `tinted`, `gray`, `plain` (fundo transparente), `destructive`, `destructive-tinted`; tamanhos `small` (36 px, Subhead 15, pílula, 44 px no toque), `regular` (44 px, Body 17 semibold), `large` (50 px). Só-ícone mantém o fundo da variante escolhida. Toque encolhe a 0,97. Disabled a 40% de opacidade e não responde. Só-ícone é quadrado de 44 px e exige `aria-label`.
- **UiTextField:** fundo `fill-2`, sem borda; no foco vira `surface` com anel `accent`. Rótulo em Footnote `label-2` acima do campo.
- **UiRow / UiSection:** células agrupadas com separador de 0,5 px, como Ajustes do iOS.
- **UiSheet:** folha de baixo no celular para escolher, mover, editar e trocar a palavra-passe (Trocar de cofre, Mover para…, Novo/Editar item).
- **UiSegmented, UiSwitch, UiSearchField, UiBadge, UiAlert, UiEmpty, UiSpinner, UiNavBar:** sempre esses, nunca um componente novo que repita um deles.
- **Item do cofre (`.item-cofre`):** no hover sobe 2 px, o fundo vira `accent/20`, ganha contorno de 1 px, sombra azul e uma barra de 3 px na cor de destaque; com movimento reduzido não sobe.
- **Campo do detalhe (`.campo-cofre`):** usuário, senha, 2FA, site e notas; no hover o fundo vira `accent/14` com barra interna de 3 px.

## Do's and Don'ts

- ✅ Alvo de toque ≥ 44 px em tudo que é clicável (`min-h-toque`).
- ✅ Contraste ≥ 4,5:1 para texto; status sempre com ícone ou rótulo, nunca só cor.
- ✅ Movimento curto e com motivo: `fade-in` 150 ms, `fade-in-up` 200 ms. Com `prefers-reduced-motion`, tudo vira instantâneo.
- ✅ Foco visível com `:focus-visible` (anel de 3 px).
- ✅ Copiar senha: retorno visual no ícone (UiIconeCopiar); som e vibração só onde o sistema permite.
- ❌ `#hex`, `text-white` solto ou cor do Tailwind padrão (`gray-*`, `blue-*`) fora de `UiButton` filled/destructive.
- ❌ Ligadura em senha, usuário ou 2FA.
- ❌ Mostrar senha sem ação explícita do usuário; o valor revelado volta a ficar oculto.
- ❌ Mais de um botão `filled` por tela; ação destrutiva com cor de destaque.
- ❌ Rolagem horizontal da página no celular.
- ❌ Copiar visual de outra marca (inclusive Proton Pass): referência de vocabulário, nunca identidade.

## Pendências conhecidas (lint de 16/12/2026)

O `npx @google/design.md lint` passa sem erro, mas acusa três contrastes abaixo de 4,5:1 que **já estão em produção**. Ficam registrados aqui até a correção, que precisa de revisão do 🎨 UI e ok do dono:

- **Botão `tinted`:** azul `#0071E3` sobre `accent/15` dá **3,83:1** (26 usos). Correção possível: fundo a 10% ou texto em azul mais escuro.
- **Verde de sucesso:** `#248A3D` sobre branco dá **4,40:1** em texto (40 usos de `text-success`). Passa como ícone e badge com rótulo, falha em texto corrido.
- **Botão `filled` no escuro:** branco sobre `#0A84FF` dá **3,65:1**. É o valor padrão da Apple, mas fica abaixo do mínimo.

Divergências de código achadas na revisão do 🎨 UI (16/12/2026), a alinhar no código:

- **Foco do campo de texto:** `UiTextField` usa `outline-none` + `ring-2 ring-accent` (2 px, opaco), diferente do anel global de 3 px a 55%.
- **Raio de 14 px** do botão large é valor arbitrário (`rounded-[14px]`); falta token no `tailwind.config.js`.
- **Sombra azul do hover do item do cofre** não é uma das sombras nomeadas.

Os tokens `label-tertiary`, `separator`, `surface-2` e `dark-separator` aparecem como "órfãos" no lint porque são usados em borda e placeholder, não em componente: o aviso é esperado.
