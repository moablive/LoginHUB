/**
 * Vínculos entre dois apps clientes — um lê os dados do outro.
 *
 * Não é o mesmo que `config/integrations.ts` descreve. Lá o vínculo é do app
 * com o HUB: a API do app apresenta a `x-api-key` e administra as contas por
 * aqui. Aqui os dois lados são apps clientes e o hub não entra na chamada — ele
 * só empresta o `id` do usuário, que é o que permite afirmar que a conta da
 * Astral Wave e a do Não Te Esquece são da mesma pessoa. E não é detalhe: no hub a
 * unicidade é `(email, app_id)`, então a mesma pessoa tem uma conta (e um id)
 * por app, e nada obriga que o e-mail seja o mesmo nos dois lados.
 *
 * Por isso o vínculo aqui é POR PESSOA, nunca por app. Estar nesta lista quer
 * dizer que os dois sistemas sabem conversar — nunca que um usuário novo já
 * esteja ligado. Quem tem conta só de um lado não tem o que ver do outro, e o
 * convite do painel não cria vínculo nenhum: o casamento das duas contas é
 * cadastrado um a um, na tabela apontada em `ledger`.
 *
 * Sem esta lista o painel não teria como mostrar o vínculo — ele não aparece em
 * nenhuma coluna de `aplicativos` nem em nenhuma tabela do hub.
 *
 * Ids = `aplicativos.id`, os mesmos de `config/integrations.ts`.
 */

export interface CrossAppLink {
  /** App que serve os dados. */
  providerId: string;
  providerName: string;
  /** App que lê os dados do outro. */
  consumerId: string;
  consumerName: string;
  /** Uma linha resumindo o que a pessoa ganha com o vínculo. */
  summary: string;
  /** O que atravessa o vínculo, em expressão curta (ex.: "calendário e comprovantes"). */
  data: string;
  /** Onde mora a linha que casa as duas contas da mesma pessoa. */
  ledger: string;
  /** Como alguém passa a ter o vínculo — o que responde "o novo usuário já vem ligado?". */
  optIn: string;
  /** O que a integração faz, item a item. */
  capabilities: string[];
}

// Vazia desde 10/12/2026: o único vínculo era Astral Wave Label → Não Te Esquece
// (agenda de lançamentos no calendário), e o Não Te Esquece deixou de depender de
// qualquer outro app. Sem itens aqui, nenhum selo "Lê o…"/"Serve o…" aparece.
export const CROSS_APP_LINKS: CrossAppLink[] = [];

/** O vínculo visto do lado de um app específico. */
export interface AppLinkView {
  link: CrossAppLink;
  /** `provider` — este app serve os dados; `consumer` — este app os lê. */
  side: "provider" | "consumer";
  /** Id do app do outro lado. */
  otherId: string;
  /** Nome do app do outro lado. */
  otherName: string;
}

/** Todos os vínculos que tocam este app, já orientados a partir dele. */
export const getAppLinks = (appId?: string): AppLinkView[] => {
  if (!appId) return [];

  // A API devolve `aplicativos.id` como NUMERO em runtime (o tipo App diz string,
  // mas o backend nao converte); sem coagir, "3" === 3 e falso e o selo some.
  const id = String(appId);

  return CROSS_APP_LINKS.flatMap<AppLinkView>((link) => {
    if (link.providerId === id) {
      return [{ link, side: "provider", otherId: link.consumerId, otherName: link.consumerName }];
    }
    if (link.consumerId === id) {
      return [{ link, side: "consumer", otherId: link.providerId, otherName: link.providerName }];
    }
    return [];
  });
};

/** Texto curto do selo, do ponto de vista do app consultado. */
export const linkBadgeLabel = ({ side, otherName }: AppLinkView) =>
  side === "provider" ? `Serve o ${otherName}` : `Lê o ${otherName}`;

/** Frase que explica o sentido dos dados, usada nos tooltips e no painel. */
export const linkDirectionLabel = ({ side, otherName }: AppLinkView) =>
  side === "provider"
    ? `Os dados saem daqui: quem lê é o ${otherName}`
    : `Os dados vêm de fora: quem serve é o ${otherName}`;
