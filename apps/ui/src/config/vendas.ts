/**
 * Apps que vendem assinatura pelo hub (preço, afiliados, assinantes — db/009).
 * Os demais são só clientes do login e não mostram o botão Vendas no painel.
 *
 * Chave = id do aplicativo no LoginHUB, a mesma de `config/integrations.ts`.
 */
const APPS_DE_VENDA = new Set<string>(["4"]); // Não Te Esquece

export const appVende = (appId?: string | number | null): boolean =>
  appId !== undefined && appId !== null && APPS_DE_VENDA.has(String(appId));
